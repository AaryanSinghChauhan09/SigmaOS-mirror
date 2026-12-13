//! SigmaOS mirror manager.
//!
//! Tracks package mirrors, records measured latency and throughput, and selects
//! the fastest enabled secure mirror for downloads using composite scoring.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::fmt;

pub mod apply;
pub mod fetch;
pub mod geo;
pub mod probe;
pub mod state;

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

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq)]
pub struct Mirror {
    pub id: String,
    pub url: String,
    pub country: String,
    pub enabled: bool,
    /// Last measured round-trip latency in milliseconds.
    #[serde(default)]
    pub latency_ms: Option<u32>,
    /// Measured download throughput in KiB/s.
    #[serde(default)]
    pub throughput_kbps: Option<u32>,
    /// ISO-8601 UTC timestamp of last probe.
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

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize, PartialEq)]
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

    /// Set full probe result (latency, optional throughput, timestamp).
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

    /// Composite score for a mirror: lower is better.
    /// Uses 30% latency rank + 70% inverse throughput rank.
    /// Returns u64::MAX for unprobed mirrors.
    pub fn composite_score(&self, mirror: &Mirror) -> u64 {
        if mirror.latency_ms.is_none() {
            return u64::MAX;
        }

        // Collect all probed mirrors for ranking context
        let mut probed: Vec<&Mirror> = self
            .mirrors
            .values()
            .filter(|m| m.enabled && m.latency_ms.is_some())
            .collect();

        if probed.is_empty() {
            return u64::MAX;
        }

        let n = probed.len() as u64;

        // Sort by latency ascending for latency rank
        probed.sort_by_key(|m| m.latency_ms.unwrap_or(u32::MAX));
        let latency_rank = probed
            .iter()
            .position(|m| m.id == mirror.id)
            .unwrap_or(probed.len()) as u64;

        // Sort by throughput descending for throughput rank
        probed.sort_by(|a, b| {
            b.throughput_kbps
                .unwrap_or(0)
                .cmp(&a.throughput_kbps.unwrap_or(0))
        });
        let throughput_rank = probed
            .iter()
            .position(|m| m.id == mirror.id)
            .unwrap_or(probed.len()) as u64;

        // composite = 30% latency rank + 70% throughput rank (scaled by 100)
        // Lower is better: latency_rank 0 = fastest, throughput_rank 0 = highest throughput
        30 * latency_rank * 100 / n.max(1) + 70 * throughput_rank * 100 / n.max(1)
    }

    /// Ranked list respecting three-tier priority and geographic tie-break.
    /// Tier 1: reachable HTTPS mirrors, by composite score
    /// Tier 2: reachable HTTP mirrors, by composite score
    /// Tier 3: enabled but unprobed mirrors, by ID
    pub fn ranked_with_geo(&self, home_country: &str) -> Vec<&Mirror> {
        let mut tier1: Vec<&Mirror> = self
            .mirrors
            .values()
            .filter(|m| m.enabled && m.is_reachable() && m.is_secure())
            .collect();
        let mut tier2: Vec<&Mirror> = self
            .mirrors
            .values()
            .filter(|m| m.enabled && m.is_reachable() && !m.is_secure())
            .collect();
        let mut tier3: Vec<&Mirror> = self
            .mirrors
            .values()
            .filter(|m| m.enabled && !m.is_reachable())
            .collect();

        let sort_fn = |a: &&Mirror, b: &&Mirror| -> std::cmp::Ordering {
            let sa = self.composite_score(a);
            let sb = self.composite_score(b);
            sa.cmp(&sb)
                .then_with(|| {
                    // geo tie-break: home country first
                    let a_home = a.country.to_uppercase() == home_country.to_uppercase();
                    let b_home = b.country.to_uppercase() == home_country.to_uppercase();
                    b_home.cmp(&a_home)
                })
                .then_with(|| a.id.cmp(&b.id))
        };

        tier1.sort_by(sort_fn);
        tier2.sort_by(sort_fn);
        tier3.sort_by(|a, b| a.id.cmp(&b.id));

        let mut result = Vec::new();
        result.extend(tier1);
        result.extend(tier2);
        result.extend(tier3);
        result
    }

    /// Enabled mirrors ordered fastest-first. Mirrors never probed
    /// sort last; insecure mirrors sort after secure ones at equal
    /// latency so TLS is preferred on ties.
    pub fn ranked(&self) -> Vec<&Mirror> {
        let mut v: Vec<&Mirror> = self.mirrors.values().filter(|m| m.enabled).collect();
        v.sort_by(|a, b| {
            let la = a.latency_ms.unwrap_or(u32::MAX);
            let lb = b.latency_ms.unwrap_or(u32::MAX);
            la.cmp(&lb)
                .then_with(|| b.is_secure().cmp(&a.is_secure()))
                .then_with(|| a.id.cmp(&b.id))
        });
        v
    }

    /// The best mirror to download from, using composite geo-aware ranking.
    pub fn best(&self) -> Option<&Mirror> {
        let home = crate::geo::home_country();
        let ranked = self.ranked_with_geo(&home);
        ranked.into_iter().next()
    }

    pub fn to_json(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string_pretty(self)
    }

    pub fn from_json(s: &str) -> Result<Self, serde_json::Error> {
        serde_json::from_str(s)
    }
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
        let best = cfg.best().unwrap();
        // insecure is faster but ranked_with_geo puts HTTPS tier first
        assert_eq!(best.id, "fast");
    }

    #[test]
    fn best_falls_back_to_insecure_when_no_secure_reachable() {
        let mut cfg = MirrorConfig::new();
        cfg.add_mirror(mirror("sec", "https://sec.example.com", true))
            .unwrap();
        cfg.add_mirror(mirror("insec", "http://insec.example.com", true))
            .unwrap();
        cfg.set_latency("insec", 10);
        let best = cfg.best().unwrap();
        assert_eq!(best.id, "insec");
    }

    #[test]
    fn best_ignores_disabled_and_unprobed_last() {
        let mut cfg = MirrorConfig::new();
        cfg.add_mirror(mirror("off", "https://off.example.com", false))
            .unwrap();
        cfg.add_mirror(mirror("unprobed", "https://unprobed.example.com", true))
            .unwrap();
        cfg.add_mirror(mirror("probed", "https://probed.example.com", true))
            .unwrap();
        cfg.set_latency("off", 1);
        cfg.set_latency("probed", 500);
        let best = cfg.best().unwrap();
        // disabled mirror with 1ms must not win
        assert_eq!(best.id, "probed");
    }

    #[test]
    fn set_latency_unknown_id_returns_false() {
        let mut cfg = MirrorConfig::new();
        assert!(!cfg.set_latency("ghost", 10));
    }

    #[test]
    fn ranked_orders_by_latency_then_security() {
        let mut cfg = MirrorConfig::new();
        cfg.add_mirror(mirror("a", "https://a.example.com", true))
            .unwrap();
        cfg.add_mirror(mirror("b", "http://b.example.com", true))
            .unwrap();
        cfg.set_latency("a", 50);
        cfg.set_latency("b", 50);
        let ranked = cfg.ranked();
        // equal latency -> secure first
        assert_eq!(ranked[0].id, "a");
        assert_eq!(ranked[1].id, "b");
    }

    #[test]
    fn json_roundtrip_preserves_latency() {
        let mut cfg = MirrorConfig::new();
        cfg.add_mirror(mirror("m", "https://m.example.com", true))
            .unwrap();
        cfg.set_latency("m", 42);
        let json = cfg.to_json().unwrap();
        let back = MirrorConfig::from_json(&json).unwrap();
        assert_eq!(back.mirrors["m"].latency_ms, Some(42));
    }

    // Additional tests for new functionality

    #[test]
    fn composite_score_unprobed_returns_max() {
        let mut cfg = MirrorConfig::new();
        cfg.add_mirror(mirror("m", "https://m.example.com", true))
            .unwrap();
        let m = cfg.mirrors.get("m").unwrap();
        assert_eq!(cfg.composite_score(m), u64::MAX);
    }

    #[test]
    fn composite_score_promotes_higher_throughput_at_equal_latency() {
        let mut cfg = MirrorConfig::new();
        let mut ma = mirror("fast-tp", "https://fast.example.com", true);
        ma.latency_ms = Some(50);
        ma.throughput_kbps = Some(10000);
        let mut mb = mirror("slow-tp", "https://slow.example.com", true);
        mb.latency_ms = Some(50);
        mb.throughput_kbps = Some(1000);
        cfg.add_mirror(ma).unwrap();
        cfg.add_mirror(mb).unwrap();
        let score_a = cfg.composite_score(cfg.mirrors.get("fast-tp").unwrap());
        let score_b = cfg.composite_score(cfg.mirrors.get("slow-tp").unwrap());
        assert!(
            score_a < score_b,
            "higher throughput should have lower score"
        );
    }

    #[test]
    fn ranked_with_geo_three_tier_ordering() {
        let mut cfg = MirrorConfig::new();
        // Tier 3: unprobed HTTPS
        cfg.add_mirror(mirror("unprobed", "https://up.example.com", true))
            .unwrap();
        // Tier 2: reachable HTTP
        let mut http_m = mirror("http-m", "http://http.example.com", true);
        http_m.latency_ms = Some(10);
        cfg.add_mirror(http_m).unwrap();
        // Tier 1: reachable HTTPS
        let mut https_m = mirror("https-m", "https://https.example.com", true);
        https_m.latency_ms = Some(50);
        cfg.add_mirror(https_m).unwrap();

        let ranked = cfg.ranked_with_geo("US");
        assert_eq!(ranked[0].id, "https-m");
        assert_eq!(ranked[1].id, "http-m");
        assert_eq!(ranked[2].id, "unprobed");
    }

    #[test]
    fn ranked_with_geo_home_country_tiebreak() {
        let mut cfg = MirrorConfig::new();
        let mut m_de = Mirror {
            id: "m-de".into(),
            url: "https://de.example.com".into(),
            country: "DE".into(),
            enabled: true,
            latency_ms: Some(50),
            throughput_kbps: Some(1000),
            last_probed: None,
        };
        let mut m_us = Mirror {
            id: "m-us".into(),
            url: "https://us.example.com".into(),
            country: "US".into(),
            enabled: true,
            latency_ms: Some(50),
            throughput_kbps: Some(1000),
            last_probed: None,
        };
        // Make them identical except country
        m_de.latency_ms = Some(50);
        m_us.latency_ms = Some(50);
        cfg.add_mirror(m_de).unwrap();
        cfg.add_mirror(m_us).unwrap();

        let ranked = cfg.ranked_with_geo("DE");
        assert_eq!(ranked[0].country, "DE");
    }

    #[test]
    fn set_probe_result_updates_all_fields() {
        let mut cfg = MirrorConfig::new();
        cfg.add_mirror(mirror("m", "https://m.example.com", true))
            .unwrap();
        let ok = cfg.set_probe_result("m", 42, Some(9000), "2024-01-01T00:00:00Z");
        assert!(ok);
        let m = cfg.mirrors.get("m").unwrap();
        assert_eq!(m.latency_ms, Some(42));
        assert_eq!(m.throughput_kbps, Some(9000));
        assert_eq!(m.last_probed.as_deref(), Some("2024-01-01T00:00:00Z"));
    }

    #[test]
    fn json_roundtrip_preserves_new_fields() {
        let mut cfg = MirrorConfig::new();
        let mut m = mirror("m", "https://m.example.com", true);
        m.throughput_kbps = Some(5000);
        m.last_probed = Some("2024-06-01T12:00:00Z".into());
        cfg.add_mirror(m).unwrap();
        let json = cfg.to_json().unwrap();
        let back = MirrorConfig::from_json(&json).unwrap();
        assert_eq!(cfg, back);
    }
}
