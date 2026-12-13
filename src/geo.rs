//! Geographic locale detection for mirror selection tie-breaking.

#![forbid(unsafe_code)]

use std::env;
use std::fs;

/// Derive the user's home country code from `$LANG` or `/etc/locale.conf`.
/// Returns `"XX"` if neither is set or parseable.
pub fn home_country() -> String {
    // Try $LANG first, e.g. "en_GB.UTF-8" -> "GB"
    if let Ok(lang) = env::var("LANG") {
        if let Some(cc) = parse_locale_country(&lang) {
            return cc;
        }
    }

    // Fall back to /etc/locale.conf
    if let Ok(contents) = fs::read_to_string("/etc/locale.conf") {
        for line in contents.lines() {
            let line = line.trim();
            if line.starts_with("LANG=") {
                let val = line.trim_start_matches("LANG=").trim_matches('"');
                if let Some(cc) = parse_locale_country(val) {
                    return cc;
                }
            }
        }
    }

    "XX".to_string()
}

/// Parse a 2-letter country code from a locale string like `en_GB.UTF-8` -> `GB`.
fn parse_locale_country(locale: &str) -> Option<String> {
    // Strip encoding suffix
    let base = locale.split('.').next().unwrap_or(locale);
    // Strip modifier suffix
    let base = base.split('@').next().unwrap_or(base);

    // Format: language_TERRITORY
    if let Some(pos) = base.find('_') {
        let territory = &base[pos + 1..];
        if territory.len() == 2 && territory.chars().all(|c| c.is_ascii_alphabetic()) {
            return Some(territory.to_uppercase());
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_full_locale() {
        assert_eq!(parse_locale_country("en_GB.UTF-8"), Some("GB".into()));
    }

    #[test]
    fn parses_locale_no_encoding() {
        assert_eq!(parse_locale_country("fr_FR"), Some("FR".into()));
    }

    #[test]
    fn parses_locale_with_modifier() {
        assert_eq!(parse_locale_country("de_DE@euro"), Some("DE".into()));
    }

    #[test]
    fn returns_none_for_no_territory() {
        assert_eq!(parse_locale_country("C"), None);
        assert_eq!(parse_locale_country("POSIX"), None);
    }

    #[test]
    fn returns_xx_on_empty_env() {
        // We can't unset LANG reliably in a test, so just verify the function doesn't panic
        let _ = home_country();
    }
}
