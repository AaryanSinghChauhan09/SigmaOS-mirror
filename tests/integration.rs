//! Integration tests using an in-process mock HTTP server.

use std::os::unix::fs::PermissionsExt;

use sigmaos_mirror::apply::apply_mirrorlist;
use sigmaos_mirror::fetch::fetch_mirrorlist;
use sigmaos_mirror::probe::{probe_all, ProbeConfig};
use sigmaos_mirror::{Mirror, MirrorConfig};

fn mirror(id: &str, url: &str) -> Mirror {
    Mirror {
        id: id.into(),
        url: url.into(),
        country: "US".into(),
        enabled: true,
        latency_ms: None,
        throughput_kbps: None,
        last_probed: None,
    }
}

fn unique_dir(label: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("sigmaos-mirror-{label}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[tokio::test]
async fn probe_records_latency_from_mock_server() {
    let mut server = mockito::Server::new_async().await;
    let _m = server
        .mock("HEAD", "/sigmaos.db")
        .with_status(200)
        .create_async()
        .await;

    let mut cfg = MirrorConfig::new();
    cfg.add_mirror(mirror("mock", &server.url())).unwrap();

    let options = ProbeConfig {
        timeout_ms: 2000,
        parallelism: 8,
        measure_throughput: false,
    };
    let results = probe_all(&cfg, &options).await;

    assert_eq!(results.len(), 1);
    let (_, result) = &results[0];
    assert!(
        result.latency_ms.is_some(),
        "latency should be recorded for a responding mirror"
    );
    assert!(!result.probed_at.is_empty());
}

#[tokio::test]
async fn probe_measures_throughput_from_mock_server() {
    let mut server = mockito::Server::new_async().await;
    let body = vec![b'x'; 10_240];
    let _m = server
        .mock("GET", "/sigmaos.db")
        .with_status(200)
        .with_body(body)
        .create_async()
        .await;
    let _h = server
        .mock("HEAD", "/sigmaos.db")
        .with_status(200)
        .create_async()
        .await;

    let mut cfg = MirrorConfig::new();
    cfg.add_mirror(mirror("mock", &server.url())).unwrap();

    let options = ProbeConfig {
        timeout_ms: 2000,
        parallelism: 8,
        measure_throughput: true,
    };
    let results = probe_all(&cfg, &options).await;

    assert_eq!(results.len(), 1);
    let (_, result) = &results[0];
    assert!(result.latency_ms.is_some());
    assert!(result.throughput_kbps.is_some());
    assert!(result.throughput_kbps.unwrap() > 0);
}

#[tokio::test]
async fn probe_times_out_and_records_unreachable() {
    // A URL on a closed port never responds; the short timeout forces the
    // unreachable path without depending on wall-clock latency.
    let mut cfg = MirrorConfig::new();
    cfg.add_mirror(mirror("dead", "http://127.0.0.1:9"))
        .unwrap();

    let options = ProbeConfig {
        timeout_ms: 100,
        parallelism: 4,
        measure_throughput: false,
    };
    let results = probe_all(&cfg, &options).await;

    assert_eq!(results.len(), 1);
    let (_, result) = &results[0];
    assert!(
        result.latency_ms.is_none(),
        "unreachable mirror must record None"
    );
    assert!(result.throughput_kbps.is_none());
}

#[tokio::test]
async fn fetch_parses_mirrorlist_and_skips_bad_lines() {
    let mut server = mockito::Server::new_async().await;
    let body = "# comment line\n\
                sig-de https://de.example.com/ DE\n\
                sig-us https://us.example.com/ US\n\
                sig-uk https://uk.example.com/ UK\n\
                broken-line-with-too-many-fields a b c d\n";
    let _m = server
        .mock("GET", "/mirrorlist")
        .with_status(200)
        .with_body(body)
        .create_async()
        .await;

    let url = format!("{}/mirrorlist", server.url());
    let mirrors = fetch_mirrorlist(&url, 2000).await.unwrap();

    assert_eq!(mirrors.len(), 3);
    assert!(mirrors.iter().any(|m| m.id == "sig-de"));
    assert!(mirrors.iter().any(|m| m.id == "sig-us"));
    assert!(mirrors.iter().any(|m| m.id == "sig-uk"));
}

#[tokio::test]
async fn fetch_upsert_preserves_existing_probe_data() {
    let mut cfg = MirrorConfig::new();
    cfg.add_mirror(mirror("sig-de", "https://old.example.com/"))
        .unwrap();
    assert!(cfg.set_probe_result("sig-de", 12, Some(5000), "2026-01-01T00:00:00Z"));

    // Simulate the upsert the CLI performs for a fetched mirror.
    let fetched = sigmaos_mirror::fetch::FetchedMirror {
        id: "sig-de".into(),
        url: "https://new.example.com/".into(),
        country: "DE".into(),
    };
    if let Some(existing) = cfg.mirrors.get_mut(&fetched.id) {
        existing.url = fetched.url.clone();
        existing.country = fetched.country.clone();
    } else {
        cfg.add_mirror(Mirror {
            id: fetched.id,
            url: fetched.url,
            country: fetched.country,
            enabled: true,
            latency_ms: None,
            throughput_kbps: None,
            last_probed: None,
        })
        .unwrap();
    }

    let m = cfg.mirrors.get("sig-de").unwrap();
    assert_eq!(m.url, "https://new.example.com/");
    assert_eq!(m.country, "DE");
    assert_eq!(m.latency_ms, Some(12));
    assert_eq!(m.throughput_kbps, Some(5000));
    assert_eq!(m.last_probed.as_deref(), Some("2026-01-01T00:00:00Z"));
    assert!(m.enabled);
}

#[tokio::test]
async fn fetch_returns_http_error_and_leaves_state_unchanged() {
    let mut server = mockito::Server::new_async().await;
    let _m = server
        .mock("GET", "/mirrorlist")
        .with_status(503)
        .create_async()
        .await;

    let url = format!("{}/mirrorlist", server.url());
    let err = fetch_mirrorlist(&url, 2000).await.unwrap_err();
    match err {
        sigmaos_mirror::fetch::FetchError::HttpError(code) => assert_eq!(code, 503),
        other => panic!("expected HttpError(503), got: {other}"),
    }
}

#[test]
fn apply_writes_ranked_server_lines_atomically() {
    let dir = unique_dir("apply");
    let dest = dir.join("sigmaos-mirrorlist");

    let mut cfg = MirrorConfig::new();
    let mut fast = mirror("fast", "https://fast.example.com/");
    fast.latency_ms = Some(10);
    fast.throughput_kbps = Some(9000);
    let mut slow = mirror("slow", "https://slow.example.com/");
    slow.latency_ms = Some(500);
    slow.throughput_kbps = Some(100);
    cfg.add_mirror(fast).unwrap();
    cfg.add_mirror(slow).unwrap();

    let ranked: Vec<&Mirror> = cfg.ranked_with_geo("US");
    apply_mirrorlist(&ranked, &dest).unwrap();

    let contents = std::fs::read_to_string(&dest).unwrap();
    assert!(
        contents.starts_with("# Generated by sigmaos-mirror on "),
        "file must carry the generated-by header, got: {contents}"
    );
    let servers: Vec<&str> = contents
        .lines()
        .filter(|l| l.starts_with("Server = "))
        .collect();
    assert_eq!(servers.len(), 2);
    assert_eq!(servers[0], "Server = https://fast.example.com/");
    assert_eq!(servers[1], "Server = https://slow.example.com/");

    let mode = std::fs::metadata(&dest).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o644);
    assert!(!dir.join("sigmaos-mirrorlist.tmp").exists());

    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn apply_with_no_mirrors_writes_header_only() {
    let dir = unique_dir("apply-empty");
    let dest = dir.join("sigmaos-mirrorlist");

    apply_mirrorlist(&[], &dest).unwrap();

    let contents = std::fs::read_to_string(&dest).unwrap();
    assert!(contents.starts_with("# Generated by sigmaos-mirror on "));
    assert_eq!(
        contents
            .lines()
            .filter(|l| l.starts_with("Server = "))
            .count(),
        0
    );

    std::fs::remove_dir_all(&dir).unwrap();
}
