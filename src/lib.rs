//! SigmaOS mirror manager.
//!
//! Tracks package mirrors, records measured latency and throughput, and
//! selects the fastest enabled secure mirror for downloads.

#![forbid(unsafe_code)]

pub mod apply;
pub mod fetch;
pub mod geo;
pub mod probe;
pub mod state;

use std::collections::BTreeMap;
use std::fmt;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug)]
pub enum MirrorError {
    InvalidMirror(String),
}
impl fmt::Display for MirrorError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidMirror(e) => write!(f, "invalid mirror: {e}"),
        }
    }
}
impl std::error::Error for MirrorError {}

#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Mirror {
    pub id: String,
    pub url: String,
    pub country: String,
    pub enabled: bool,
    /// Last measured round-trip latency in milliseconds.
    #[serde(default)]
    pub latency_ms: Option<u32>,
    /// Last measured download throughput in KiB/s.
    #[serde(default)]
    pub throughput_kbps: Option<u32>,
    /// ISO-8601 UTC timestamp of the last probe.
    #[serde(default)]
    pub last_probed: Option<String>,
}

impl Mirror {
    /// Whether the mirror uses TLS.
    pub fn is_secure(&self) -> bool {
        self.url.starts_with("https://")
    }

    /// Whether the mirror has been probed and responded.
    pub fn is_reachable(&self) -> bool {
        self.latency_ms.is_some()
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct MirrorConfig {
    pub mirrors: BTreeMap<String, Mirror>,
}

impl MirrorConfig {
    pub fn new() -> Self {
        Self {
            mirrors: BTreeMap::new(),
        }
    }
    pub fn add_mirror(&mut self, mirror: Mirror) -> Result<(), MirrorError> {
        if mirror.url.is_empty() {
            return Err(MirrorError::InvalidMirror("url empty".into()));
        }
        if !mirror.url.starts_with("http://") && !mirror.url.starts_with("https://") {
            return Err(MirrorError::InvalidMirror(format!(
                "unsupported scheme in {}",
                mirror.url
            )));
        }
        self.mirrors.insert(mirror.id.clone(), mirror);
        Ok(())
    }
    pub fn list_mirrors(&self) -> Vec<&Mirror> {
        self.mirrors.values().collect()
    }

    /// Record a latency probe result for a mirror.
    pub fn set_latency(&mut self, id: &str, latency_ms: u32) -> bool {
        match self.mirrors.get_mut(id) {
            Some(m) => {
                m.latency_ms = Some(latency_ms);
                true
            }
            None => false,
        }
    }

    /// Record a full probe result (latency plus optional throughput) for a
    /// mirror. Returns `false` when the mirror id is unknown.
    pub fn set_probe_result(
        &mut self,
        id: &str,
        latency_ms: u32,
        throughput_kbps: Option<u32>,
        probed_at: &str,
    ) -> bool {
        match self.mirrors.get_mut(id) {
            Some(m) => {
                m.latency_ms = Some(latency_ms);
                m.throughput_kbps = throughput_kbps;
                m.last_probed = Some(probed_at.to_string());
                true
            }
            None => false,
        }
    }

    /// Record that a mirror did not answer its probe, clearing any stale
    /// latency and throughput data while keeping the probe timestamp.
    pub fn clear_probe_result(&mut self, id: &str, probed_at: &str) -> bool {
        match self.mirrors.get_mut(id) {
            Some(m) => {
                m.latency_ms = None;
                m.throughput_kbps = None;
                m.last_probed = Some(probed_at.to_string());
                true
            }
            None => false,
        }
    }

    /// Upsert fetched mirrors: existing entries keep their `enabled` flag and
    /// probe data while `url` and `country` are refreshed; new entries are
    /// added enabled. Returns the number of mirrors applied.
    pub fn upsert_fetched(&mut self, fetched: &[fetch::FetchedMirror]) -> usize {
        let mut applied = 0;
        for entry in fetched {
            if let Some(mirror) = self.mirrors.get_mut(&entry.id) {
                mirror.url = entry.url.clone();
                mirror.country = entry.country.clone();
                applied += 1;
            } else {
                let mirror = Mirror {
                    id: entry.id.clone(),
                    url: entry.url.clone(),
                    country: entry.country.clone(),
                    enabled: true,
                    latency_ms: None,
                    throughput_kbps: None,
                    last_probed: None,
                };
                if self.add_mirror(mirror).is_ok() {
                    applied += 1;
                }
            }
        }
        applied
    }

    /// Enabled mirrors probed so far (the population used for ranking).
    fn probed_enabled(&self) -> Vec<&Mirror> {
        self.mirrors
            .values()
            .filter(|m| m.enabled && m.latency_ms.is_some())
            .collect()
    }

    /// Composite score for a mirror; lower is better.
    ///
    /// Unprobed mirrors score `u64::MAX`. When every enabled probed mirror
    /// carries throughput data, the score is the weighted rank sum
    /// `30 * latency_rank + 70 * throughput_rank` (0-based ranks, lower is
    /// better for both). Otherwise ranking falls back to latency only and
    /// the score is the latency in milliseconds.
    pub fn composite_score(&self, mirror: &Mirror) -> u64 {
        let Some(latency) = mirror.latency_ms else {
            return u64::MAX;
        };
        let probed = self.probed_enabled();
        let throughput_available =
            !probed.is_empty() && probed.iter().all(|m| m.throughput_kbps.is_some());
        if !throughput_available {
            return u64::from(latency);
        }
        let latency_rank = probed
            .iter()
            .filter(|m| m.latency_ms.unwrap_or(u32::MAX) < latency)
            .count() as u64;
        let throughput = mirror.throughput_kbps.unwrap_or(0);
        let throughput_rank = probed
            .iter()
            .filter(|m| m.throughput_kbps.unwrap_or(0) > throughput)
            .count() as u64;
        30 * latency_rank + 70 * throughput_rank
    }

    /// Enabled mirrors ordered by the three-tier priority order from the
    /// mirror contract: reachable HTTPS first, then reachable HTTP, then
    /// unprobed enabled mirrors. Inside a tier, mirrors sort by composite
    /// score, then home-country match, then mirror id for determinism.
    pub fn ranked_with_geo(&self, home_country: &str) -> Vec<&Mirror> {
        let tier = |m: &Mirror| match (m.is_reachable(), m.is_secure()) {
            (true, true) => 0,
            (true, false) => 1,
            _ => 2,
        };
        let mut ranked: Vec<&Mirror> = self.mirrors.values().filter(|m| m.enabled).collect();
        ranked.sort_by(|a, b| {
            tier(a)
                .cmp(&tier(b))
                .then_with(|| self.composite_score(a).cmp(&self.composite_score(b)))
                .then_with(|| (b.country == home_country).cmp(&(a.country == home_country)))
                .then_with(|| a.id.cmp(&b.id))
        });
        ranked
    }

    /// Enabled mirrors ordered fastest-first, using the geographic
    /// tie-break derived from the system locale.
    pub fn ranked(&self) -> Vec<&Mirror> {
        self.ranked_with_geo(&geo::home_country())
    }

    /// The best mirror to download from: fastest reachable secure
    /// mirror, falling back to fastest reachable insecure one, then
    /// any enabled mirror, then `None`.
    pub fn best(&self) -> Option<&Mirror> {
        let ranked = self.ranked();
        ranked
            .iter()
            .find(|m| m.is_reachable() && m.is_secure())
            .or_else(|| ranked.iter().find(|m| m.is_reachable()))
            .or_else(|| ranked.first())
            .copied()
    }

    pub fn to_json(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string_pretty(self)
    }
    pub fn from_json(s: &str) -> Result<Self, serde_json::Error> {
        serde_json::from_str(s)
    }
}

/// Current time as an ISO-8601 UTC timestamp, dependency-free.
pub fn iso8601_utc_now() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    iso8601_from_unix(secs)
}

/// Convert a Unix timestamp (seconds) to `YYYY-MM-DDTHH:MM:SSZ`.
pub fn iso8601_from_unix(secs: u64) -> String {
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let (year, month, day) = civil_from_days(days);
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z",
        year,
        month,
        day,
        rem / 3_600,
        (rem % 3_600) / 60,
        rem % 60
    )
}

/// Howard Hinnant's days-from-civil inverse: days since 1970-01-01 to
/// (year, month, day) in the proleptic Gregorian calendar.
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if month <= 2 { year + 1 } else { year };
    (year, month as u32, day as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mirror(id: &str, url: &str, enabled: bool) -> Mirror {
        Mirror {
            id: id.into(),
            url: url.into(),
            country: "US".into(),
            enabled,
            latency_ms: None,
            throughput_kbps: None,
            last_probed: None,
        }
    }

    #[test]
    fn test_add_mirror() {
        let mut cfg = MirrorConfig::new();
        cfg.add_mirror(mirror("1", "https://mirror.example.com", true))
            .unwrap();
        assert_eq!(cfg.list_mirrors().len(), 1);
    }

    #[test]
    fn add_mirror_rejects_bad_scheme() {
        let mut cfg = MirrorConfig::new();
        assert!(cfg
            .add_mirror(mirror("x", "ftp://mirror.example.com", true))
            .is_err());
        assert!(cfg.add_mirror(mirror("y", "", true)).is_err());
    }

    #[test]
    fn best_prefers_fastest_secure_reachable() {
        // Arrange
        let mut cfg = MirrorConfig::new();
        cfg.add_mirror(mirror("slow", "https://slow.example.com", true))
            .unwrap();
        cfg.add_mirror(mirror("fast", "https://fast.example.com", true))
            .unwrap();
        cfg.add_mirror(mirror("insecure", "http://insecure.example.com", true))
            .unwrap();
        cfg.set_latency("slow", 200);
        cfg.set_latency("fast", 20);
        cfg.set_latency("insecure", 5);
        // Act
        let best = cfg.best().unwrap();
        // Assert: insecure is faster but secure+reachable wins over it
        assert_eq!(best.id, "fast");
    }

    #[test]
    fn best_falls_back_to_insecure_when_no_secure_reachable() {
        // Arrange
        let mut cfg = MirrorConfig::new();
        cfg.add_mirror(mirror("sec", "https://sec.example.com", true))
            .unwrap();
        cfg.add_mirror(mirror("insec", "http://insec.example.com", true))
            .unwrap();
        cfg.set_latency("insec", 10);
        // Act
        let best = cfg.best().unwrap();
        // Assert
        assert_eq!(best.id, "insec");
    }

    #[test]
    fn best_ignores_disabled_and_unprobed_last() {
        // Arrange
        let mut cfg = MirrorConfig::new();
        cfg.add_mirror(mirror("off", "https://off.example.com", false))
            .unwrap();
        cfg.add_mirror(mirror("unprobed", "https://unprobed.example.com", true))
            .unwrap();
        cfg.add_mirror(mirror("probed", "https://probed.example.com", true))
            .unwrap();
        cfg.set_latency("off", 1);
        cfg.set_latency("probed", 500);
        // Act
        let best = cfg.best().unwrap();
        // Assert: disabled mirror with 1ms must not win
        assert_eq!(best.id, "probed");
    }

    #[test]
    fn set_latency_unknown_id_returns_false() {
        let mut cfg = MirrorConfig::new();
        assert!(!cfg.set_latency("ghost", 10));
    }

    #[test]
    fn ranked_orders_by_latency_then_security() {
        // Arrange
        let mut cfg = MirrorConfig::new();
        cfg.add_mirror(mirror("a", "https://a.example.com", true))
            .unwrap();
        cfg.add_mirror(mirror("b", "http://b.example.com", true))
            .unwrap();
        cfg.set_latency("a", 50);
        cfg.set_latency("b", 50);
        // Act
        let ranked = cfg.ranked();
        // Assert: equal latency -> secure first
        assert_eq!(ranked[0].id, "a");
        assert_eq!(ranked[1].id, "b");
    }

    #[test]
    fn json_roundtrip_preserves_latency() {
        // Arrange
        let mut cfg = MirrorConfig::new();
        cfg.add_mirror(mirror("m", "https://m.example.com", true))
            .unwrap();
        cfg.set_latency("m", 42);
        // Act
        let json = cfg.to_json().unwrap();
        let back = MirrorConfig::from_json(&json).unwrap();
        // Assert
        assert_eq!(back.mirrors["m"].latency_ms, Some(42));
    }

    #[test]
    fn composite_score_unprobed_mirror_is_max() {
        let mut cfg = MirrorConfig::new();
        cfg.add_mirror(mirror("m", "https://m.example.com", true))
            .unwrap();
        let m = cfg.mirrors["m"].clone();
        assert_eq!(cfg.composite_score(&m), u64::MAX);
    }

    #[test]
    fn composite_score_prefers_higher_throughput_at_equal_latency() {
        let mut cfg = MirrorConfig::new();
        cfg.add_mirror(mirror("a", "https://a.example.com", true))
            .unwrap();
        cfg.add_mirror(mirror("b", "https://b.example.com", true))
            .unwrap();
        cfg.set_probe_result("a", 40, Some(5_000), "2026-12-13T00:00:00Z");
        cfg.set_probe_result("b", 40, Some(500), "2026-12-13T00:00:00Z");
        let a = cfg.mirrors["a"].clone();
        let b = cfg.mirrors["b"].clone();
        assert!(cfg.composite_score(&a) < cfg.composite_score(&b));
    }

    #[test]
    fn composite_score_falls_back_to_latency_without_throughput() {
        let mut cfg = MirrorConfig::new();
        cfg.add_mirror(mirror("a", "https://a.example.com", true))
            .unwrap();
        cfg.add_mirror(mirror("b", "https://b.example.com", true))
            .unwrap();
        cfg.set_probe_result("a", 40, None, "2026-12-13T00:00:00Z");
        cfg.set_probe_result("b", 80, None, "2026-12-13T00:00:00Z");
        let a = cfg.mirrors["a"].clone();
        let b = cfg.mirrors["b"].clone();
        assert!(cfg.composite_score(&a) < cfg.composite_score(&b));
    }

    #[test]
    fn ranked_with_geo_orders_three_tiers() {
        let mut cfg = MirrorConfig::new();
        cfg.add_mirror(mirror("plain", "https://plain.example.com", true))
            .unwrap();
        cfg.add_mirror(mirror("insec", "http://insec.example.com", true))
            .unwrap();
        cfg.add_mirror(mirror("sec", "https://sec.example.com", true))
            .unwrap();
        cfg.set_probe_result("insec", 5, None, "2026-12-13T00:00:00Z");
        cfg.set_probe_result("sec", 500, None, "2026-12-13T00:00:00Z");
        let ranked = cfg.ranked_with_geo("DE");
        assert_eq!(
            ranked.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(),
            vec!["sec", "insec", "plain"]
        );
    }

    #[test]
    fn ranked_with_geo_breaks_ties_by_home_country_then_id() {
        let mut cfg = MirrorConfig::new();
        let mut near = mirror("zz-near", "https://zz.example.com", true);
        near.country = "DE".into();
        let mut far = mirror("aa-far", "https://aa.example.com", true);
        far.country = "US".into();
        cfg.add_mirror(far).unwrap();
        cfg.add_mirror(near).unwrap();
        cfg.set_probe_result("zz-near", 40, Some(1_000), "2026-12-13T00:00:00Z");
        cfg.set_probe_result("aa-far", 40, Some(1_000), "2026-12-13T00:00:00Z");
        let ranked = cfg.ranked_with_geo("DE");
        assert_eq!(ranked[0].id, "zz-near");
        assert_eq!(ranked[1].id, "aa-far");
    }

    #[test]
    fn set_probe_result_unknown_id_returns_false() {
        let mut cfg = MirrorConfig::new();
        assert!(!cfg.set_probe_result("ghost", 5, None, "t"));
        assert!(!cfg.clear_probe_result("ghost", "t"));
    }

    #[test]
    fn clear_probe_result_marks_mirror_unreachable() {
        let mut cfg = MirrorConfig::new();
        cfg.add_mirror(mirror("m", "https://m.example.com", true))
            .unwrap();
        cfg.set_probe_result("m", 30, Some(900), "2026-12-13T00:00:00Z");
        assert!(cfg.clear_probe_result("m", "2026-12-13T01:00:00Z"));
        let m = &cfg.mirrors["m"];
        assert_eq!(m.latency_ms, None);
        assert_eq!(m.throughput_kbps, None);
        assert_eq!(m.last_probed.as_deref(), Some("2026-12-13T01:00:00Z"));
    }

    #[test]
    fn upsert_fetched_preserves_enabled_and_probe_data() {
        let mut cfg = MirrorConfig::new();
        cfg.add_mirror(mirror("old", "https://old.example.com", true))
            .unwrap();
        cfg.mirrors.get_mut("old").unwrap().enabled = false;
        cfg.set_probe_result("old", 25, Some(2_000), "2026-12-13T00:00:00Z");
        let fetched = vec![
            fetch::FetchedMirror {
                id: "old".into(),
                url: "https://new.example.com/".into(),
                country: "FR".into(),
            },
            fetch::FetchedMirror {
                id: "fresh".into(),
                url: "https://fresh.example.com/".into(),
                country: "DE".into(),
            },
        ];
        let applied = cfg.upsert_fetched(&fetched);
        assert_eq!(applied, 2);
        assert_eq!(cfg.mirrors.len(), 2);
        let old = &cfg.mirrors["old"];
        assert_eq!(old.url, "https://new.example.com/");
        assert_eq!(old.country, "FR");
        assert!(!old.enabled);
        assert_eq!(old.latency_ms, Some(25));
        assert_eq!(old.throughput_kbps, Some(2_000));
        let fresh = &cfg.mirrors["fresh"];
        assert!(fresh.enabled);
        assert_eq!(fresh.latency_ms, None);
    }

    #[test]
    fn iso8601_conversion_matches_known_epoch_values() {
        assert_eq!(iso8601_from_unix(0), "1970-01-01T00:00:00Z");
        assert_eq!(iso8601_from_unix(1_000_000_000), "2001-09-09T01:46:40Z");
        assert_eq!(iso8601_from_unix(1_765_606_400), "2025-12-13T06:13:20Z");
    }
}
