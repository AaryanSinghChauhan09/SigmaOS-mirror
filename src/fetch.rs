//! Mirrorlist fetching and parsing.

use std::fmt;
use std::time::Duration;

/// Default remote mirrorlist consumed by `sigmaos-mirror fetch`.
pub const DEFAULT_MIRRORLIST_URL: &str = "https://repo.sigmaos.dev/mirrorlist";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FetchedMirror {
    pub id: String,
    pub url: String,
    pub country: String,
}

#[derive(Debug)]
pub enum FetchError {
    Network(String),
    HttpError(u16),
}

impl fmt::Display for FetchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Network(detail) => write!(f, "network error: {detail}"),
            Self::HttpError(status) => write!(f, "mirrorlist download failed with HTTP {status}"),
        }
    }
}
impl std::error::Error for FetchError {}

/// Download and parse a mirrorlist from `url`.
///
/// Blank lines and `#` comments are skipped; every data line must parse as
/// `<id> <url> <country>`. Unparseable lines produce a warning, not a
/// failure.
pub async fn fetch_mirrorlist(
    url: &str,
    timeout_ms: u64,
) -> Result<Vec<FetchedMirror>, FetchError> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_millis(timeout_ms.max(1)))
        .build()
        .map_err(|err| FetchError::Network(err.to_string()))?;
    let resp = client
        .get(url)
        .send()
        .await
        .map_err(|err| FetchError::Network(err.to_string()))?;
    let status = resp.status().as_u16();
    tracing::debug!("mirrorlist GET {url} -> {status}");
    if status >= 400 {
        return Err(FetchError::HttpError(status));
    }
    let body = resp
        .text()
        .await
        .map_err(|err| FetchError::Network(err.to_string()))?;
    Ok(parse_mirrorlist(&body))
}

/// Parse mirrorlist text into mirrors, warning and skipping bad lines.
pub fn parse_mirrorlist(body: &str) -> Vec<FetchedMirror> {
    let mut mirrors = Vec::new();
    for line in body.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let parts: Vec<&str> = trimmed.split_whitespace().collect();
        if parts.len() != 3 {
            tracing::warn!("skipping unparseable mirrorlist line: {trimmed}");
            continue;
        }
        let url = parts[1];
        if !url.starts_with("http://") && !url.starts_with("https://") {
            tracing::warn!(
                "skipping mirror '{id}' with unsupported URL scheme: {url}",
                id = parts[0]
            );
            continue;
        }
        mirrors.push(FetchedMirror {
            id: parts[0].to_string(),
            url: url.to_string(),
            country: parts[2].to_string(),
        });
    }
    mirrors
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_skips_comments_and_blank_lines() {
        let body = "# comment\n\nsigma-de https://de.example.com/ DE\n";
        let mirrors = parse_mirrorlist(body);
        assert_eq!(mirrors.len(), 1);
        assert_eq!(mirrors[0].id, "sigma-de");
        assert_eq!(mirrors[0].url, "https://de.example.com/");
        assert_eq!(mirrors[0].country, "DE");
    }

    #[test]
    fn parse_warns_and_continues_on_bad_lines() {
        let body =
            "good https://good.example.com/ GB\nbad-line\nother ftp://other.example.com/ FR\n";
        let mirrors = parse_mirrorlist(body);
        assert_eq!(mirrors.len(), 1);
        assert_eq!(mirrors[0].id, "good");
    }
}
