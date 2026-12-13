//! Concurrent mirror probing: HEAD latency plus optional throughput GET.

use crate::MirrorConfig;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::Semaphore;

/// Well-known file used as the probe target on every mirror.
const PROBE_PATH: &str = "sigmaos.db";

#[derive(Debug, Clone)]
pub struct ProbeConfig {
    /// Per-request timeout in milliseconds.
    pub timeout_ms: u64,
    /// Maximum number of concurrent probes.
    pub parallelism: usize,
    /// Whether to follow the latency probe with a timed throughput GET.
    pub measure_throughput: bool,
}

impl Default for ProbeConfig {
    fn default() -> Self {
        Self {
            timeout_ms: 2_000,
            parallelism: 8,
            measure_throughput: false,
        }
    }
}

#[derive(Debug, Clone)]
pub struct ProbeResult {
    /// Round-trip latency in milliseconds; `None` means unreachable.
    pub latency_ms: Option<u32>,
    /// Measured download throughput in KiB/s when requested and reachable.
    pub throughput_kbps: Option<u32>,
    /// ISO-8601 UTC timestamp of this probe.
    pub probed_at: String,
}

/// Probe every enabled mirror in `cfg` concurrently, capped at
/// `options.parallelism` in-flight requests.
pub async fn probe_all(cfg: &MirrorConfig, options: &ProbeConfig) -> Vec<(String, ProbeResult)> {
    let client = match reqwest::Client::builder()
        .timeout(Duration::from_millis(options.timeout_ms.max(1)))
        .build()
    {
        Ok(client) => client,
        Err(err) => {
            tracing::error!("probe client build failed: {err}");
            return Vec::new();
        }
    };
    let semaphore = Arc::new(Semaphore::new(options.parallelism.max(1)));
    let mut handles = Vec::new();
    for mirror in cfg.mirrors.values().filter(|m| m.enabled) {
        let client = client.clone();
        let semaphore = Arc::clone(&semaphore);
        let url = mirror.url.clone();
        let id = mirror.id.clone();
        let measure_throughput = options.measure_throughput;
        handles.push(tokio::spawn(async move {
            let _permit = semaphore.acquire_owned().await.ok();
            let result = probe_one(&client, &url, measure_throughput).await;
            (id, result)
        }));
    }
    let mut results = Vec::new();
    for handle in handles {
        if let Ok((id, result)) = handle.await {
            tracing::info!(
                "probed {} latency={}ms throughput={}KiB/s reachable={}",
                id,
                match result.latency_ms {
                    Some(v) => v.to_string(),
                    None => "none".to_string(),
                },
                match result.throughput_kbps {
                    Some(v) => v.to_string(),
                    None => "none".to_string(),
                },
                result.latency_ms.is_some()
            );
            results.push((id, result));
        }
    }
    results.sort_by(|a, b| a.0.cmp(&b.0));
    results
}

async fn probe_one(client: &reqwest::Client, url: &str, measure_throughput: bool) -> ProbeResult {
    let probed_at = crate::iso8601_utc_now();
    let mut result = ProbeResult {
        latency_ms: None,
        throughput_kbps: None,
        probed_at,
    };
    let target = join_url(url, PROBE_PATH);
    let started = Instant::now();
    let head = client.head(&target).send().await;
    let reachable_target = match head {
        Ok(resp) if resp.status() == reqwest::StatusCode::NOT_FOUND => {
            tracing::debug!("probe HEAD {target} -> 404, retrying mirror root");
            let root = ensure_trailing_slash(url);
            match client.head(&root).send().await {
                Ok(resp) if resp.status().is_success() => Some(root),
                Ok(resp) => {
                    tracing::debug!("probe HEAD {root} -> {}", resp.status());
                    None
                }
                Err(err) => {
                    tracing::debug!("probe HEAD {root} failed: {err}");
                    None
                }
            }
        }
        Ok(resp) if resp.status().is_success() => Some(target),
        Ok(resp) => {
            tracing::debug!("probe HEAD {target} -> {}", resp.status());
            None
        }
        Err(err) => {
            tracing::debug!("probe HEAD {target} failed: {err}");
            None
        }
    };
    let Some(target) = reachable_target else {
        return result;
    };
    result.latency_ms = Some(started.elapsed().as_millis().clamp(1, u32::MAX as u128) as u32);
    if measure_throughput {
        result.throughput_kbps = measure(client, &target).await;
    }
    result
}

async fn measure(client: &reqwest::Client, url: &str) -> Option<u32> {
    let started = Instant::now();
    let resp = match client.get(url).send().await {
        Ok(resp) if resp.status().is_success() => resp,
        Ok(resp) => {
            tracing::debug!("throughput GET {url} -> {}", resp.status());
            return None;
        }
        Err(err) => {
            tracing::debug!("throughput GET {url} failed: {err}");
            return None;
        }
    };
    let bytes = match resp.bytes().await {
        Ok(bytes) => bytes.len() as u128,
        Err(err) => {
            tracing::debug!("throughput GET {url} body failed: {err}");
            return None;
        }
    };
    let micros = started.elapsed().as_micros().max(1);
    let kbps = (bytes * 1_000_000) / 1024 / micros;
    Some(kbps.clamp(1, u32::MAX as u128) as u32)
}

fn join_url(base: &str, path: &str) -> String {
    if base.ends_with('/') {
        format!("{base}{path}")
    } else {
        format!("{base}/{path}")
    }
}

fn ensure_trailing_slash(url: &str) -> String {
    if url.ends_with('/') {
        url.to_string()
    } else {
        format!("{url}/")
    }
}
