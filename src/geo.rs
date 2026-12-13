//! Geographic preference derived from the system locale.

/// Fallback country code when no territory can be determined.
pub const UNKNOWN_COUNTRY: &str = "XX";

/// Derive the user's home country from `$LANG`, falling back to
/// `/etc/locale.conf`, then to `"XX"`.
pub fn home_country() -> String {
    if let Some(value) = std::env::var_os("LANG") {
        let country = territory_from_locale(&value.to_string_lossy());
        if country != UNKNOWN_COUNTRY {
            return country;
        }
    }
    if let Ok(text) = std::fs::read_to_string("/etc/locale.conf") {
        for line in text.lines() {
            if let Some(rest) = line.trim().strip_prefix("LANG=") {
                let country = territory_from_locale(rest.trim());
                if country != UNKNOWN_COUNTRY {
                    return country;
                }
            }
        }
    }
    UNKNOWN_COUNTRY.to_string()
}

/// Extract the ISO 3166-1 territory segment from a locale string such as
/// `en_GB.UTF-8` (`GB`), `fr_FR` (`FR`), or `de_DE@euro` (`DE`).
/// Returns `"XX"` when the string carries no usable territory.
pub fn territory_from_locale(locale: &str) -> String {
    let core = locale.split('.').next().unwrap_or(locale);
    let core = core.split('@').next().unwrap_or(core);
    let mut segments = core.split('_');
    let _language = segments.next().unwrap_or("");
    let territory = segments.next().unwrap_or("");
    let valid = territory.len() == 2 && territory.chars().all(|c| c.is_ascii_alphabetic());
    if valid {
        territory.to_ascii_uppercase()
    } else {
        UNKNOWN_COUNTRY.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn territory_from_utf8_locale() {
        assert_eq!(territory_from_locale("en_GB.UTF-8"), "GB");
    }

    #[test]
    fn territory_from_plain_locale() {
        assert_eq!(territory_from_locale("fr_FR"), "FR");
    }

    #[test]
    fn territory_from_modifier_locale() {
        assert_eq!(territory_from_locale("de_DE@euro"), "DE");
    }

    #[test]
    fn territory_missing_falls_back() {
        assert_eq!(territory_from_locale("C"), UNKNOWN_COUNTRY);
        assert_eq!(territory_from_locale("POSIX"), UNKNOWN_COUNTRY);
        assert_eq!(territory_from_locale("en"), UNKNOWN_COUNTRY);
        assert_eq!(territory_from_locale(""), UNKNOWN_COUNTRY);
    }
}
