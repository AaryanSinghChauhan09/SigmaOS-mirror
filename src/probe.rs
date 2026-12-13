//! Concurrent mirror probing for latency and throughput measurement.

#![forbid(unsafe_code)]

use std::sync::Arc;
use std::time::Instant;

use tokio::sync::Semaphore;
use tokio::time::timeout;
use tracing::{debug, info};

use crate::MirrorConfig;

/// Configuration for the probe operation.
pub struct ProbeConfig {
    /// Timeout per probe in milliseconds (default: 2000).
    pub timeout_ms: u64,
    /// Maximum concurrent probes (default: 8).
    pub parallelism: usize,
    /// Whether to measure throughput with a GET request.
    pub measure_throughput: bool,
}

impl Default for ProbeConfig {
    fn default() -> Self {
        Self {
            timeout_ms: 2000,
            parallelism: 8,
            measure_throughput: false,
        }
    }
}

/// Result of probing a single mirror.
pub struct ProbeResult {
    /// Round-trip latency in ms, or None if unreachable.
    pub latency_ms: Option<u32>,
    /// Throughput in KiB/s, or None if not measured or unreachable.
    pub throughput_kbps: Option<u32>,
    /// ISO-8601 UTC timestamp of this probe.
    pub probed_at: String,
}

/// Probe all enabled mirrors concurrently.
/// Returns a list of `(mirror_id, ProbeResult)`.
pub async fn probe_all(cfg: &MirrorConfig, options: &ProbeConfig) -> Vec<(String, ProbeResult)> {
    let semaphore = Arc::new(Semaphore::new(options.parallelism));
    let timeout_ms = options.timeout_ms;
    let measure_throughput = options.measure_throughput;

    let client = match reqwest::Client::builder()
        .use_rustls_tls()
        .timeout(std::time::Duration::from_millis(timeout_ms))
        .build()
    {
        Ok(c) => Arc::new(c),
        Err(e) => {
            tracing::error!("sigmaos-mirror: failed to build HTTP client: {}", e);
            return vec![];
        }
    };

    let mirrors: Vec<(String, String)> = cfg
        .mirrors
        .values()
        .filter(|m| m.enabled)
        .map(|m| (m.id.clone(), m.url.clone()))
        .collect();

    let mut handles = Vec::new();

    for (id, url) in mirrors {
        let sem = Arc::clone(&semaphore);
        let client = Arc::clone(&client);

        let handle = tokio::spawn(async move {
            let _permit = sem.acquire().await.unwrap();
            let probed_at = chrono_now();

            // Try HEAD <url>/sigmaos.db, fallback to HEAD <url>/
            let probe_url = format!("{}/sigmaos.db", url.trim_end_matches('/'));
            let fallback_url = url.trim_end_matches('/').to_string();

            debug!("sigmaos-mirror: probing {} at {}", id, probe_url);

            let start = Instant::now();
            let head_result = timeout(
                std::time::Duration::from_millis(timeout_ms),
                client.head(&probe_url).send(),
            )
            .await;

            let (latency_ms, probe_succeeded_url) = match head_result {
                Ok(Ok(resp)) if resp.status().is_success() || resp.status().as_u16() == 404 => {
                    let latency = start.elapsed().as_millis() as u32;
                    debug!(
                        "sigmaos-mirror: {} responded {} in {}ms",
                        id,
                        resp.status(),
                        latency
                    );
                    if resp.status().as_u16() == 404 {
                        // fallback to root
                        let start2 = Instant::now();
                        let fb = timeout(
                            std::time::Duration::from_millis(timeout_ms),
                            client.head(&fallback_url).send(),
                        )
                        .await;
                        match fb {
                            Ok(Ok(r)) if r.status().is_success() || r.status().as_u16() < 500 => {
                                let lat2 = start2.elapsed().as_millis() as u32;
                                (Some(lat2), Some(fallback_url))
                            }
                            _ => (None, None),
                        }
                    } else {
                        (Some(latency), Some(probe_url.clone()))
                    }
                }
                Ok(Ok(resp)) => {
                    debug!("sigmaos-mirror: {} returned HTTP {}", id, resp.status());
                    (None, None)
                }
                Ok(Err(e)) => {
                    debug!("sigmaos-mirror: {} request error: {}", id, e);
                    (None, None)
                }
                Err(_) => {
                    debug!("sigmaos-mirror: {} timed out", id);
                    (None, None)
                }
            };

            let mut throughput_kbps = None;

            if measure_throughput {
                if let Some(tp_url) = probe_succeeded_url.as_ref() {
                    let tp_start = Instant::now();
                    let get_result = timeout(
                        std::time::Duration::from_millis(timeout_ms * 5),
                        client.get(tp_url).send(),
                    )
                    .await;

                    if let Ok(Ok(resp)) = get_result {
                        if resp.status().is_success() {
                            if let Ok(data) = resp.bytes().await {
                                let bytes = data.len() as u64;
                                let elapsed = tp_start.elapsed().as_secs_f64();
                                if elapsed > 0.0 && bytes > 0 {
                                    throughput_kbps =
                                        Some((bytes as f64 / elapsed / 1024.0) as u32);
                                }
                            }
                        }
                    }
                }
            }

            info!(
                "sigmaos-mirror: probed {} latency={:?}ms throughput={:?}KiB/s reachable={}",
                id,
                latency_ms,
                throughput_kbps,
                latency_ms.is_some()
            );

            (
                id,
                ProbeResult {
                    latency_ms,
                    throughput_kbps,
                    probed_at,
                },
            )
        });
        handles.push(handle);
    }

    let mut results = Vec::new();
    for handle in handles {
        if let Ok(r) = handle.await {
            results.push(r);
        }
    }
    results
}

/// Return current UTC time as an ISO-8601 string.
fn chrono_now() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    // Format as ISO-8601 UTC without external chrono dependency
    format_iso8601(secs)
}

fn format_iso8601(secs: u64) -> String {
    // Simple ISO-8601 UTC formatter
    let days_since_epoch = secs / 86400;
    let time_of_day = secs % 86400;

    let h = time_of_day / 3600;
    let m = (time_of_day % 3600) / 60;
    let s = time_of_day % 60;

    // Convert days since epoch (1970-01-01) to date
    let (year, month, day) = days_to_date(days_since_epoch as u32);

    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z",
        year, month, day, h, m, s
    )
}

fn days_to_date(mut days: u32) -> (u32, u32, u32) {
    let mut year = 1970u32;
    loop {
        let days_in_year = if is_leap(year) { 366 } else { 365 };
        if days < days_in_year {
            break;
        }
        days -= days_in_year;
        year += 1;
    }
    let month_days = [
        31,
        if is_leap(year) { 29 } else { 28 },
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ];
    let mut month = 1u32;
    for &md in &month_days {
        if days < md {
            break;
        }
        days -= md;
        month += 1;
    }
    (year, month, days + 1)
}

fn is_leap(year: u32) -> bool {
    (year.is_multiple_of(4) && !year.is_multiple_of(100)) || year.is_multiple_of(400)
}
