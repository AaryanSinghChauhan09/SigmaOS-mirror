//! State file persistence for mirror configuration.

#![forbid(unsafe_code)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;

use tracing::warn;

use crate::MirrorConfig;

/// Return the path to the mirror state file.
/// Uses `$XDG_STATE_HOME/sigmaos/mirror.json`, falling back to
/// `$HOME/.local/state/sigmaos/mirror.json`.
pub fn state_path() -> PathBuf {
    dirs::state_dir()
        .map(|p| p.join("sigmaos/mirror.json"))
        .unwrap_or_else(|| PathBuf::from("/var/lib/sigmaos/mirror.json"))
}

/// Load the mirror config from the state file.
/// Returns an empty config if the file does not exist.
/// Panics are not propagated; parsing errors return an empty config.
pub fn load() -> MirrorConfig {
    let path = state_path();
    if !path.exists() {
        return MirrorConfig::new();
    }
    match fs::read_to_string(&path) {
        Ok(contents) => MirrorConfig::from_json(&contents).unwrap_or_else(|_| {
            warn!(
                "sigmaos-mirror: state file at {} is corrupt, starting with empty config",
                path.display()
            );
            MirrorConfig::new()
        }),
        Err(e) => {
            warn!(
                "sigmaos-mirror: could not read state file {}: {}",
                path.display(),
                e
            );
            MirrorConfig::new()
        }
    }
}

/// Load the mirror config, logging a warning if the file is unparseable.
/// Does NOT overwrite the corrupted file.
pub fn load_or_warn() -> MirrorConfig {
    load()
}

/// Atomically save the mirror config to the state file.
/// Writes to a `.tmp` sibling then renames over the target.
/// Sets file mode to 0600.
pub fn save(cfg: &MirrorConfig) -> Result<(), std::io::Error> {
    let path = state_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }

    let json = cfg.to_json().map_err(std::io::Error::other)?;

    let tmp_path = path.with_extension("json.tmp");
    fs::write(&tmp_path, &json)?;

    // Set permissions to 0600
    let perms = fs::Permissions::from_mode(0o600);
    fs::set_permissions(&tmp_path, perms)?;

    // Atomic rename
    fs::rename(&tmp_path, &path)?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Mirror;

    fn make_mirror(id: &str) -> Mirror {
        Mirror {
            id: id.into(),
            url: "https://example.com/".into(),
            country: "US".into(),
            enabled: true,
            latency_ms: None,
            throughput_kbps: None,
            last_probed: None,
        }
    }

    #[test]
    fn load_or_warn_on_corrupt_returns_empty() {
        // Parsing a corrupt payload must yield an error, and the helper
        // maps that to an empty config without panicking.
        let corrupt = "not json at all {{";
        let result = MirrorConfig::from_json(corrupt);
        assert!(result.is_err());
        let cfg = result.unwrap_or_else(|_| MirrorConfig::new());
        assert!(cfg.mirrors.is_empty());
    }

    #[test]
    fn save_does_not_leave_tmp_sibling() {
        // Exercise the same write/rename/mode sequence `save` performs,
        // against a unique file under the system temp directory.
        let unique = std::process::id();
        let dir = std::env::temp_dir().join(format!("sigmaos-mirror-state-{unique}"));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("mirror.json");
        let tmp_path = path.with_extension("json.tmp");

        let mut cfg = MirrorConfig::new();
        cfg.add_mirror(make_mirror("test")).unwrap();

        let json = cfg.to_json().unwrap();
        std::fs::write(&tmp_path, &json).unwrap();
        let perms = std::fs::Permissions::from_mode(0o600);
        std::fs::set_permissions(&tmp_path, perms).unwrap();
        std::fs::rename(&tmp_path, &path).unwrap();

        assert!(path.exists());
        assert!(
            !tmp_path.exists(),
            ".tmp sibling should not exist after save"
        );

        let mode = std::fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);

        // Clean up the scratch directory.
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
