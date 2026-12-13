//! State-file persistence: path resolution, load, atomic save.

use crate::MirrorConfig;
use std::fs;
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

/// Resolve the state file path. `SIGMAOS_MIRROR_STATE` overrides the
/// default location so tests and automation can isolate state.
pub fn state_path() -> PathBuf {
    if let Some(custom) = std::env::var_os("SIGMAOS_MIRROR_STATE") {
        if !custom.is_empty() {
            return PathBuf::from(custom);
        }
    }
    dirs::state_dir()
        .map(|p| p.join("sigmaos").join("mirror.json"))
        .unwrap_or_else(|| PathBuf::from("/var/lib/sigmaos/mirror.json"))
}

/// Load the state file from the default location. A missing or corrupt
/// file yields an empty configuration and a warning; the corrupt file is
/// never overwritten by loading alone.
pub fn load() -> MirrorConfig {
    load_at(&state_path())
}

/// `load()` against an explicit path.
pub fn load_at(path: &Path) -> MirrorConfig {
    match fs::read_to_string(path) {
        Ok(text) => match MirrorConfig::from_json(&text) {
            Ok(cfg) => cfg,
            Err(err) => {
                tracing::warn!(
                    "corrupt state file {}: {}; starting from empty state",
                    path.display(),
                    err
                );
                MirrorConfig::new()
            }
        },
        Err(err) if err.kind() == io::ErrorKind::NotFound => MirrorConfig::new(),
        Err(err) => {
            tracing::warn!(
                "unreadable state file {}: {}; starting from empty state",
                path.display(),
                err
            );
            MirrorConfig::new()
        }
    }
}

/// Persist `cfg` to the default state location atomically with mode 0600.
pub fn save(cfg: &MirrorConfig) -> io::Result<()> {
    save_at(&state_path(), cfg)
}

/// `save()` against an explicit path.
pub fn save_at(path: &Path, cfg: &MirrorConfig) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)?;
        }
    }
    let json = cfg.to_json().map_err(|err| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("state serialize failed: {err}"),
        )
    })?;
    let file_name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "mirror.json".to_string());
    let tmp = path.with_file_name(format!("{file_name}.tmp"));
    let result = write_atomic(&tmp, path, json.as_bytes(), 0o600);
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

/// Shared atomic-write helper: write `tmp`, set its mode, rename into place.
pub(crate) fn write_atomic(tmp: &Path, dest: &Path, bytes: &[u8], mode: u32) -> io::Result<()> {
    fs::write(tmp, bytes)?;
    fs::set_permissions(tmp, fs::Permissions::from_mode(mode))?;
    fs::rename(tmp, dest)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Mirror;

    fn temp_path(tag: &str) -> PathBuf {
        let unique = format!("sigmaos-mirror-state-{}-{}.json", std::process::id(), tag);
        std::env::temp_dir().join(unique)
    }

    #[test]
    fn load_at_missing_file_returns_empty_config() {
        let path = temp_path("missing");
        let cfg = load_at(&path);
        assert!(cfg.mirrors.is_empty());
    }

    #[test]
    fn load_at_corrupt_file_returns_empty_config_without_panic() {
        let path = temp_path("corrupt");
        fs::write(&path, "{ not json").ok();
        let cfg = load_at(&path);
        assert!(cfg.mirrors.is_empty());
        fs::remove_file(&path).ok();
    }

    #[test]
    fn save_at_is_atomic_with_mode_0600_and_no_tmp_leftover() {
        let path = temp_path("atomic");
        let mut cfg = MirrorConfig::new();
        cfg.add_mirror(Mirror {
            id: "m".into(),
            url: "https://m.example.com".into(),
            country: "DE".into(),
            enabled: true,
            latency_ms: Some(12),
            throughput_kbps: Some(3400),
            last_probed: Some("2026-12-13T00:00:00Z".into()),
        })
        .ok();
        save_at(&path, &cfg).ok();

        let mode = fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        let tmp = path.with_file_name(format!(
            "{}.tmp",
            path.file_name().unwrap().to_string_lossy()
        ));
        assert!(!tmp.exists());
        assert_eq!(load_at(&path).mirrors.len(), 1);
        fs::remove_file(&path).ok();
    }
}
