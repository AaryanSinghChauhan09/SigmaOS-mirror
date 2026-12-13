//! Property-based tests for mirror selection, scoring, persistence, and
//! CLI robustness against arbitrary input.

use proptest::prelude::*;
use sigmaos_mirror::{Mirror, MirrorConfig};
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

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

fn any_country() -> impl Strategy<Value = String> {
    "[A-Z]{2}"
}

fn any_id() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9]{0,7}"
}

fn any_host() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9]{0,7}.example.com"
}

fn any_mirror() -> impl Strategy<Value = Mirror> {
    (
        any_id(),
        any_host(),
        any_country(),
        any::<bool>(),
        proptest::option::of(0u32..=5_000),
        proptest::option::of(0u32..=50_000),
        proptest::option::of("[0-9]{4}-[0-9]{2}-[0-9]{2}T00:00:00Z"),
        any::<bool>(),
    )
        .prop_map(
            |(id, host, country, enabled, latency, throughput, probed, secure)| {
                let scheme = if secure { "https://" } else { "http://" };
                Mirror {
                    id: format!("m-{id}"),
                    url: format!("{scheme}{host}/"),
                    country,
                    enabled,
                    latency_ms: latency,
                    throughput_kbps: throughput,
                    last_probed: probed,
                }
            },
        )
}

fn any_config() -> impl Strategy<Value = MirrorConfig> {
    proptest::collection::vec(any_mirror(), 0..=8).prop_map(|mirrors| {
        let mut cfg = MirrorConfig::new();
        for mirror in mirrors {
            cfg.add_mirror(mirror).ok();
        }
        cfg
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    /// Property 1: best() never returns a disabled mirror.
    #[test]
    fn best_is_never_disabled(cfg in any_config()) {
        match cfg.best() {
            Some(mirror) => prop_assert!(mirror.enabled),
            None => prop_assert!(cfg.mirrors.values().all(|m| !m.enabled)),
        }
    }

    /// Property 2: with any reachable HTTPS mirror enabled, best() is secure.
    #[test]
    fn best_prefers_reachable_https(
        cfg in any_config(),
        host in any_host(),
    ) {
        let mut cfg = cfg;
        cfg.add_mirror(Mirror {
            id: "secure-probe".into(),
            url: format!("https://{host}/"),
            country: "DE".into(),
            enabled: true,
            latency_ms: Some(10),
            throughput_kbps: Some(1_000),
            last_probed: Some("2026-12-13T00:00:00Z".into()),
        })
        .ok();
        let best = cfg.best().expect("an enabled reachable mirror exists");
        prop_assert!(best.is_secure());
    }

    /// Property 3: equal latency, higher throughput -> lower composite score.
    #[test]
    fn higher_throughput_scores_lower(
        latency in 0u32..=5_000,
        low in 0u32..=40_000,
        boost in 1u32..=9_000,
        host_a in any_host(),
        host_b in any_host(),
    ) {
        let mut cfg = MirrorConfig::new();
        cfg.add_mirror(Mirror {
            id: "fast-pipe".into(),
            url: format!("https://{host_a}/"),
            country: "DE".into(),
            enabled: true,
            latency_ms: Some(latency),
            throughput_kbps: Some(low + boost),
            last_probed: None,
        })
        .ok();
        cfg.add_mirror(Mirror {
            id: "slow-pipe".into(),
            url: format!("https://{host_b}/"),
            country: "DE".into(),
            enabled: true,
            latency_ms: Some(latency),
            throughput_kbps: Some(low),
            last_probed: None,
        })
        .ok();
        let fast = cfg.mirrors["fast-pipe"].clone();
        let slow = cfg.mirrors["slow-pipe"].clone();
        prop_assert!(cfg.composite_score(&fast) < cfg.composite_score(&slow));
    }

    /// Property 4: JSON round-trip preserves every field of every mirror.
    #[test]
    fn json_roundtrip_preserves_config(cfg in any_config()) {
        let json = cfg.to_json().expect("serialization succeeds");
        let back = MirrorConfig::from_json(&json).expect("deserialization succeeds");
        prop_assert_eq!(back, cfg);
    }

    /// Property 5: arbitrary printable-ASCII CLI args never panic.
    #[test]
    fn cli_never_panics_on_arbitrary_args(
        args in proptest::collection::vec(
            proptest::collection::vec(
                any::<char>().prop_filter("printable ascii", |c| {
                    (*c as u32) >= 0x20 && (*c as u32) <= 0x7e
                }),
                0..=8
            ).prop_map(|chars| chars.into_iter().collect::<String>()),
            0..=4
        ),
    ) {
        static COUNTER: AtomicUsize = AtomicUsize::new(0);
        let tag = COUNTER.fetch_add(1, Ordering::Relaxed);
        let state_path = std::env::temp_dir().join(format!(
            "sigmaos-mirror-prop-state-{}-{tag}.json",
            std::process::id()
        ));
        let binary = binary_path();
        let output = Command::new(binary)
            .args(&args)
            .env("SIGMAOS_MIRROR_STATE", &state_path)
            .output()
            .expect("binary launches");
        prop_assert!(output.status.code().is_some());
        prop_assert!(std::str::from_utf8(&output.stdout).is_ok());
        prop_assert!(std::str::from_utf8(&output.stderr).is_ok());
        std::fs::remove_file(&state_path).ok();
    }
}
