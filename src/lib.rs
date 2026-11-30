//! SigmaOS mirror manager.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::fmt;

#[derive(Debug)]
pub enum MirrorError { InvalidMirror(String), }
impl fmt::Display for MirrorError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self { Self::InvalidMirror(e) => write!(f, "invalid mirror: {e}"), }
    }
}
impl std::error::Error for MirrorError {}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Mirror { pub id: String, pub url: String, pub country: String, pub enabled: bool }

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct MirrorConfig { pub mirrors: BTreeMap<String, Mirror> }

impl MirrorConfig {
    pub fn new() -> Self { Self { mirrors: BTreeMap::new() } }
    pub fn add_mirror(&mut self, mirror: Mirror) -> Result<(), MirrorError> {
        if mirror.url.is_empty() { return Err(MirrorError::InvalidMirror("url empty".into())); }
        self.mirrors.insert(mirror.id.clone(), mirror);
        Ok(())
    }
    pub fn list_mirrors(&self) -> Vec<&Mirror> { self.mirrors.values().collect() }
    pub fn to_json(&self) -> Result<String, serde_json::Error> { serde_json::to_string_pretty(self) }
    pub fn from_json(s: &str) -> Result<Self, serde_json::Error> { serde_json::from_str(s) }
}

#[cfg(test)]
mod tests { use super::*; #[test] fn test_add_mirror() { let mut cfg = MirrorConfig::new(); cfg.add_mirror(Mirror { id: "1".to_string(), url: "https://mirror.example.com".to_string(), country: "US".to_string(), enabled: true }).unwrap(); assert_eq!(cfg.list_mirrors().len(), 1); } }
