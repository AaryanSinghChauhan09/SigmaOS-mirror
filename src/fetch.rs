//! Mirrorlist fetching from a remote URL.

#![forbid(unsafe_code)]

use tracing::{debug, info, warn};

/// A mirror record parsed from a remote mirrorlist.
#[derive(Debug, Clone)]
pub struct FetchedMirror {
    pub id: String,
    pub url: String,
    pub country: String,
}

/// Errors that can occur while fetching a mirrorlist.
#[derive(Debug)]
pub enum FetchError {
    Network(String),
    HttpError(u16),
}

impl std::fmt::Display for FetchError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Network(e) => write!(f, "network error: {e}"),
            Self::HttpError(code) => write!(f, "HTTP error: {code}"),
        }
    }
}

impl std::error::Error for FetchError {}

/// Download and parse a mirrorlist from `url`.
/// Lines starting with `#` or empty are skipped.
/// Each data line: `<id> <url> <country>`.
pub async fn fetch_mirrorlist(
    url: &str,
    timeout_ms: u64,
) -> Result<Vec<FetchedMirror>, FetchError> {
    debug!("sigmaos-mirror: fetching mirrorlist from {}", url);

    let client = reqwest::Client::builder()
        .use_rustls_tls()
        .timeout(std::time::Duration::from_millis(timeout_ms))
        .build()
        .map_err(|e| FetchError::Network(e.to_string()))?;

    let resp = client
        .get(url)
        .send()
        .await
        .map_err(|e| FetchError::Network(e.to_string()))?;

    debug!(
        "sigmaos-mirror: mirrorlist fetch response status {}",
        resp.status()
    );

    if resp.status().as_u16() >= 400 {
        return Err(FetchError::HttpError(resp.status().as_u16()));
    }

    let body = resp
        .text()
        .await
        .map_err(|e| FetchError::Network(e.to_string()))?;

    let mut mirrors = Vec::new();
    for line in body.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }

        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.len() != 3 {
            warn!(
                "sigmaos-mirror: skipping unparseable mirrorlist line: {:?}",
                line
            );
            continue;
        }

        let id = parts[0];
        let mirror_url = parts[1];
        let country = parts[2];

        // Reject URLs that don't start with http:// or https://
        if !mirror_url.starts_with("http://") && !mirror_url.starts_with("https://") {
            warn!(
                "sigmaos-mirror: skipping mirror {} with invalid URL scheme: {}",
                id, mirror_url
            );
            continue;
        }

        mirrors.push(FetchedMirror {
            id: id.to_string(),
            url: mirror_url.to_string(),
            country: country.to_string(),
        });
    }

    info!(
        "sigmaos-mirror: fetched {} mirrors from {}",
        mirrors.len(),
        url
    );

    Ok(mirrors)
}
