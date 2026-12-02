//! SigmaOS mirror manager.
//!
//! Tracks package mirrors, records measured latency, and selects the
//! fastest enabled secure mirror for downloads.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::fmt;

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

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Mirror {
    pub id: String,
    pub url: String,
    pub country: String,
    pub enabled: bool,
    /// Last measured round-trip latency in milliseconds.
    #[serde(default)]
    pub latency_ms: Option<u32>,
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

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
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
}
