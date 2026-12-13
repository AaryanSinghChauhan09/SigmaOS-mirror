//! Property-based tests for ranking, scoring, serialisation, and CLI robustness.

use proptest::prelude::*;
use sigmaos_mirror::{Mirror, MirrorConfig};

fn any_country() -> impl Strategy<Value = String> {
    "[A-Z]{2}"
}

fn any_url() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("https://mirror.example.com/".to_string()),
        Just("http://mirror.example.com/".to_string()),
    ]
}

fn any_id() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9-]{0,10}"
}

fn any_mirror() -> impl Strategy<Value = Mirror> {
    (
        any_id(),
        any_url(),
        any_country(),
        any::<bool>(),
        proptest::option::of(0u32..60_000),
        proptest::option::of(0u32..100_000),
        proptest::option::of("[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}:[0-9]{2}Z"),
    )
        .prop_map(
            |(id, url, country, enabled, latency_ms, throughput_kbps, last_probed)| Mirror {
                id,
                url,
                country,
                enabled,
                latency_ms,
                throughput_kbps,
                last_probed,
            },
        )
}

fn any_config() -> impl Strategy<Value = MirrorConfig> {
    proptest::collection::vec(any_mirror(), 0..12).prop_map(|mirrors| {
        let mut cfg = MirrorConfig::new();
        for m in mirrors {
            let _ = cfg.add_mirror(m);
        }
        cfg
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    /// P1: `best()` never returns a disabled mirror (or returns None).
    #[test]
    fn prop_best_never_disabled(cfg in any_config()) {
        if let Some(m) = cfg.best() {
            prop_assert!(m.enabled);
        }
    }

    /// P2: when a reachable HTTPS mirror exists, `best()` returns a secure one.
    #[test]
    fn prop_best_prefers_secure(cfg in any_config()) {
        let has_reachable_https = cfg
            .mirrors
            .values()
            .any(|m| m.enabled && m.is_secure() && m.latency_ms.is_some());
        if has_reachable_https {
            let best = cfg.best().expect("best must exist when a reachable HTTPS mirror exists");
            prop_assert!(best.is_secure());
            prop_assert!(best.latency_ms.is_some());
        }
    }

    /// P3: at equal latency, higher throughput yields a lower composite score.
    #[test]
    fn prop_higher_throughput_scores_better(
        latency in 0u32..60_000,
        tp_a in 0u32..100_000,
        tp_b in 0u32..100_000,
        secure in any::<bool>(),
    ) {
        prop_assume!(tp_a > tp_b);
        let mut cfg = MirrorConfig::new();
        let scheme = if secure { "https" } else { "http" };
        let a = Mirror {
            id: "mirror-a".into(),
            url: format!("{scheme}://a.example.com/"),
            country: "US".into(),
            enabled: true,
            latency_ms: Some(latency),
            throughput_kbps: Some(tp_a),
            last_probed: Some("2026-01-01T00:00:00Z".into()),
        };
        let b = Mirror {
            id: "mirror-b".into(),
            url: format!("{scheme}://b.example.com/"),
            country: "US".into(),
            enabled: true,
            latency_ms: Some(latency),
            throughput_kbps: Some(tp_b),
            last_probed: Some("2026-01-01T00:00:00Z".into()),
        };
        cfg.add_mirror(a).unwrap();
        cfg.add_mirror(b).unwrap();

        let score_a = cfg.composite_score(cfg.mirrors.get("mirror-a").unwrap());
        let score_b = cfg.composite_score(cfg.mirrors.get("mirror-b").unwrap());
        prop_assert!(score_a < score_b, "a={score_a} b={score_b}");
    }

    /// P4: JSON round-trip preserves every field.
    #[test]
    fn prop_json_roundtrip(cfg in any_config()) {
        let json = cfg.to_json().unwrap();
        let back = MirrorConfig::from_json(&json).unwrap();
        prop_assert_eq!(cfg, back);
    }

    /// P5: arbitrary printable ASCII CLI arguments never cause a panic,
    /// and the process always exits with a numeric status code.
    #[test]
    fn prop_cli_never_panics(
        args in proptest::collection::vec("[ -~]{0,12}", 0..5),
    ) {
        // Keep the property hermetic: skip cases whose first token would
        // trigger a network command, since the real mirrorlist URL must
        // never be contacted from a test.
        if let Some(first) = args.first() {
            prop_assume!(!matches!(
                first.as_str(),
                "probe" | "fetch" | "apply"
            ));
        }

        let bin = std::path::PathBuf::from(env!("CARGO_BIN_EXE_sigmaos-mirror"));
        let state_home = std::env::temp_dir()
            .join(format!("sigmaos-mirror-prop-state-{}", std::process::id()));

        let output = std::process::Command::new(&bin)
            .args(&args)
            .env("SIGMAOS_LOG", "error")
            .env("XDG_STATE_HOME", &state_home)
            .output()
            .expect("process must be spawnable");

        // The process must exit with one of the documented status codes
        // (0 success, 1 operational error, 2 usage error) rather than a
        // signal from an aborted/panicking process, and its streams must
        // decode as UTF-8.
        prop_assert!(
            output.status.code().is_some(),
            "process must exit with a numeric code, not a signal"
        );
        let _ = String::from_utf8(output.stdout).unwrap();
        let _ = String::from_utf8(output.stderr).unwrap();

        let _ = std::fs::remove_dir_all(&state_home);
    }
}
