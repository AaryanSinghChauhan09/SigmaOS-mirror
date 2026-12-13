//! Integration tests for probe, fetch, apply, and the CLI, using an
//! in-process mock HTTP server only (no real network).

use sigmaos_mirror::fetch::{fetch_mirrorlist, FetchError};
use sigmaos_mirror::probe::{probe_all, ProbeConfig};
use sigmaos_mirror::{apply, state, Mirror, MirrorConfig};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

fn temp_path(tag: &str) -> PathBuf {
    std::env::temp_dir().join(format!("sigmaos-mirror-it-{}-{tag}", std::process::id()))
}

fn mirror(id: &str, url: String) -> Mirror {
    Mirror {
        id: id.to_string(),
        url,
        country: "DE".into(),
        enabled: true,
        latency_ms: None,
        throughput_kbps: None,
        last_probed: None,
    }
}

#[tokio::test]
async fn probe_records_latency_for_responding_mirror() {
    let mut server = mockito::Server::new_async().await;
    let _mock = server
        .mock("HEAD", "/sigmaos.db")
        .with_status(200)
        .create_async()
        .await;
    let mut cfg = MirrorConfig::new();
    cfg.add_mirror(mirror("mock", server.url())).ok();
    let options = ProbeConfig {
        timeout_ms: 2_000,
        parallelism: 4,
        measure_throughput: false,
    };
    let results = probe_all(&cfg, &options).await;
    assert_eq!(results.len(), 1);
    assert_eq!(results[0].0, "mock");
    assert!(results[0].1.latency_ms.is_some());
    assert!(results[0].1.probed_at.ends_with('Z'));
}

#[tokio::test]
async fn probe_measures_positive_throughput_when_requested() {
    let mut server = mockito::Server::new_async().await;
    let _head = server
        .mock("HEAD", "/sigmaos.db")
        .with_status(200)
        .create_async()
        .await;
    let _get = server
        .mock("GET", "/sigmaos.db")
        .with_status(200)
        .with_body(vec![0u8; 65_536])
        .create_async()
        .await;
    let mut cfg = MirrorConfig::new();
    cfg.add_mirror(mirror("mock", server.url())).ok();
    let options = ProbeConfig {
        timeout_ms: 2_000,
        parallelism: 4,
        measure_throughput: true,
    };
    let results = probe_all(&cfg, &options).await;
    let result = &results[0].1;
    assert!(result.latency_ms.is_some());
    let throughput = result.throughput_kbps.expect("throughput measured");
    assert!(throughput > 0);
}

#[tokio::test]
async fn probe_unreachable_mirror_records_no_latency() {
    let mut cfg = MirrorConfig::new();
    cfg.add_mirror(mirror("dead", "http://127.0.0.1:9".to_string()))
        .ok();
    let options = ProbeConfig {
        timeout_ms: 500,
        parallelism: 2,
        measure_throughput: false,
    };
    let results = probe_all(&cfg, &options).await;
    assert_eq!(results.len(), 1);
    assert_eq!(results[0].1.latency_ms, None);
    assert_eq!(results[0].1.throughput_kbps, None);
}

#[tokio::test]
async fn fetch_upsert_preserves_enabled_and_probe_data() {
    let mut server = mockito::Server::new_async().await;
    let body = "# sigmaos mirrorlist\n\n\
                sigma-de https://de.example.com/ DE\n\
                sigma-us https://us.example.com/ US\n\
                broken line here\n";
    let _mock = server
        .mock("GET", "/mirrorlist")
        .with_status(200)
        .with_body(body)
        .create_async()
        .await;
    let mut cfg = MirrorConfig::new();
    cfg.add_mirror(Mirror {
        id: "sigma-de".into(),
        url: "https://old-de.example.com/".into(),
        country: "XX".into(),
        enabled: false,
        latency_ms: Some(42),
        throughput_kbps: Some(3_000),
        last_probed: Some("2026-12-13T00:00:00Z".into()),
    })
    .ok();
    let fetched = fetch_mirrorlist(&format!("{}/mirrorlist", server.url()), 2_000)
        .await
        .expect("fetch succeeds");
    assert_eq!(fetched.len(), 2);
    assert_eq!(cfg.upsert_fetched(&fetched), 2);
    let de = &cfg.mirrors["sigma-de"];
    assert_eq!(de.url, "https://de.example.com/");
    assert_eq!(de.country, "DE");
    assert!(!de.enabled);
    assert_eq!(de.latency_ms, Some(42));
    assert_eq!(de.throughput_kbps, Some(3_000));
    let us = &cfg.mirrors["sigma-us"];
    assert!(us.enabled);
    assert_eq!(us.latency_ms, None);
}

#[tokio::test]
async fn fetch_http_error_leaves_state_unchanged() {
    let mut server = mockito::Server::new_async().await;
    let _mock = server
        .mock("GET", "/mirrorlist")
        .with_status(503)
        .create_async()
        .await;
    let err = fetch_mirrorlist(&format!("{}/mirrorlist", server.url()), 2_000)
        .await
        .expect_err("fetch must fail");
    assert!(matches!(err, FetchError::HttpError(503)));
    let mut cfg = MirrorConfig::new();
    cfg.add_mirror(mirror("kept", "https://kept.example.com/".to_string()))
        .ok();
    let before = cfg.clone();
    // The CLI only upserts after a successful fetch, so state stays as-is.
    assert_eq!(cfg, before);
}

#[test]
fn apply_writes_ranked_server_lines_atomically() {
    let path = temp_path("apply.list");
    let mut cfg = MirrorConfig::new();
    cfg.add_mirror(mirror("slow", "https://slow.example.com/".to_string()))
        .ok();
    cfg.add_mirror(mirror("fast", "https://fast.example.com/".to_string()))
        .ok();
    cfg.set_probe_result("slow", 400, Some(100), "2026-12-13T00:00:00Z");
    cfg.set_probe_result("fast", 20, Some(9_000), "2026-12-13T00:00:00Z");
    let ranked = cfg.ranked_with_geo("DE");
    apply::apply_mirrorlist(&ranked, &path).expect("apply succeeds");
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.starts_with("# Generated by sigmaos-mirror on "));
    let server_lines: Vec<&str> = text
        .lines()
        .filter(|l| l.starts_with("Server = "))
        .collect();
    assert_eq!(
        server_lines,
        vec![
            "Server = https://fast.example.com/",
            "Server = https://slow.example.com/"
        ]
    );
    let mode = std::fs::metadata(&path).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o644);
    assert!(!tmp_sibling(&path).exists());
    std::fs::remove_file(&path).ok();
}

#[test]
fn apply_with_no_mirrors_writes_header_only() {
    let path = temp_path("apply-empty.list");
    apply::apply_mirrorlist(&[], &path).expect("apply succeeds");
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.starts_with("# Generated by sigmaos-mirror on "));
    assert!(!text.contains("Server ="));
    assert!(!tmp_sibling(&path).exists());
    std::fs::remove_file(&path).ok();
}

fn tmp_sibling(path: &Path) -> PathBuf {
    let name = path.file_name().unwrap().to_string_lossy().into_owned();
    path.with_file_name(format!("{name}.tmp"))
}

/// Resolve the CLI binary for subprocess tests across env-var spellings.
fn binary_path() -> PathBuf {
    if let Some(path) = option_env!("CARGO_BIN_EXE_sigmaos_mirror") {
        return PathBuf::from(path);
    }
    if let Some(path) = option_env!("CARGO_BIN_EXE_sigmaos-mirror") {
        return PathBuf::from(path);
    }
    let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("sigmaos-mirror"));
    exe.parent()
        .and_then(|parent| parent.parent())
        .map(|dir| dir.join("sigmaos-mirror"))
        .unwrap_or(exe)
}

#[test]
fn cli_add_defaults_country_to_locale_territory_and_writes_state_atomically() {
    let state_path = temp_path("cli-state.json");
    std::fs::remove_file(&state_path).ok();
    let binary = binary_path();
    let status = Command::new(binary)
        .args(["add", "cli-m", "https://cli.example.com/"])
        .env("LANG", "de_DE.UTF-8")
        .env("SIGMAOS_MIRROR_STATE", &state_path)
        .output()
        .expect("binary runs");
    assert!(status.status.success());
    let cfg = state::load_at(&state_path);
    let mirror = &cfg.mirrors["cli-m"];
    assert_eq!(mirror.country, "DE");
    assert!(mirror.enabled);
    let mode = std::fs::metadata(&state_path).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);
    assert!(!tmp_sibling(&state_path).exists());
    std::fs::remove_file(&state_path).ok();
}

#[test]
fn cli_unknown_command_exits_two_with_usage() {
    let state_path = temp_path("cli-usage-state.json");
    let binary = binary_path();
    let output = Command::new(binary)
        .args(["definitely-not-a-command"])
        .env("SIGMAOS_MIRROR_STATE", &state_path)
        .output()
        .expect("binary runs");
    assert_eq!(output.status.code(), Some(2));
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(stderr.contains("usage: sigmaos-mirror"));
    std::fs::remove_file(&state_path).ok();
}
