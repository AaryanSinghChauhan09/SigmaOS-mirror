#![forbid(unsafe_code)]

use std::env;
use std::path::PathBuf;

use tracing::error;

use sigmaos_mirror::apply::apply_mirrorlist;
use sigmaos_mirror::fetch::fetch_mirrorlist;
use sigmaos_mirror::geo::home_country;
use sigmaos_mirror::probe::{probe_all, ProbeConfig};
use sigmaos_mirror::state;
use sigmaos_mirror::Mirror;

fn usage() -> ! {
    eprintln!(
        "usage: sigmaos-mirror <command> [options]

commands:
  add <id> <url> [--country <CC>]       Add a mirror (country defaults to XX)
  list                                   List all mirrors with probe data if available
  enable <id>                            Enable a mirror
  disable <id>                           Disable a mirror
  remove <id>                            Remove a mirror
  best                                   Print the best mirror
  rank                                   Print mirrors ranked by score
  path                                   Print state file path
  probe [--timeout <ms>] [--throughput]  Probe all enabled mirrors
  fetch [--url <URL>]                    Fetch mirrorlist from URL
  apply [--pacman-conf <path>]           Write pacman mirrorlist file
"
    );
    std::process::exit(2);
}

#[tokio::main]
async fn main() {
    // Initialize tracing subscriber, controlled by SIGMAOS_LOG env var
    let filter = env::var("SIGMAOS_LOG").unwrap_or_else(|_| "warn".to_string());
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new(&filter)),
        )
        .with_writer(std::io::stderr)
        .init();

    let args: Vec<String> = env::args().skip(1).collect();
    if args.is_empty() {
        usage();
    }

    let result = dispatch(args).await;
    if let Err(e) = result {
        eprintln!("sigmaos-mirror: {}", e);
        std::process::exit(1);
    }
}

async fn dispatch(args: Vec<String>) -> Result<(), Box<dyn std::error::Error>> {
    match args[0].as_str() {
        "add" => cmd_add(&args),
        "list" => cmd_list(),
        "enable" => cmd_enable(&args),
        "disable" => cmd_disable(&args),
        "remove" => cmd_remove(&args),
        "best" => cmd_best(),
        "rank" => cmd_rank(),
        "path" => {
            println!("{}", state::state_path().display());
            Ok(())
        }
        "probe" => cmd_probe(&args).await,
        "fetch" => cmd_fetch(&args).await,
        "apply" => cmd_apply(&args),
        _ => {
            eprintln!("sigmaos-mirror: unknown command: {}", args[0]);
            std::process::exit(2);
        }
    }
}

fn cmd_add(args: &[String]) -> Result<(), Box<dyn std::error::Error>> {
    // add <id> <url> [--country <CC>]
    if args.len() < 3 {
        eprintln!("sigmaos-mirror: usage: add <id> <url> [--country <CC>]");
        std::process::exit(2);
    }
    let id = &args[1];
    let url = &args[2];

    let mut country = "XX".to_string();
    let mut i = 3;
    while i < args.len() {
        if args[i] == "--country" {
            i += 1;
            if i >= args.len() {
                return Err("sigmaos-mirror: --country requires a value".into());
            }
            country = args[i].clone();
        }
        i += 1;
    }

    let mut cfg = state::load();
    cfg.add_mirror(Mirror {
        id: id.clone(),
        url: url.clone(),
        country,
        enabled: true,
        latency_ms: None,
        throughput_kbps: None,
        last_probed: None,
    })?;
    state::save(&cfg)?;
    println!("sigmaos-mirror: mirror '{}' added", id);
    Ok(())
}

fn cmd_list() -> Result<(), Box<dyn std::error::Error>> {
    let cfg = state::load();
    let home = home_country();
    let ranked = cfg.ranked_with_geo(&home);
    for mirror in ranked {
        let status = if mirror.enabled {
            "[enabled]"
        } else {
            "[disabled]"
        };
        let probe_info = match (&mirror.last_probed, mirror.latency_ms) {
            (Some(ts), Some(_lat)) => {
                let score = cfg.composite_score(mirror);
                let score_str = if score == u64::MAX {
                    "unscored".to_string()
                } else {
                    score.to_string()
                };
                format!(" [probed {}, score {}]", ts, score_str)
            }
            _ => String::new(),
        };
        println!(
            "{}: {} ({}) {}{}",
            mirror.id, mirror.url, mirror.country, status, probe_info
        );
    }
    Ok(())
}

fn cmd_enable(args: &[String]) -> Result<(), Box<dyn std::error::Error>> {
    if args.len() != 2 {
        eprintln!("sigmaos-mirror: usage: enable <id>");
        std::process::exit(2);
    }
    let mut cfg = state::load();
    if let Some(m) = cfg.mirrors.get_mut(&args[1]) {
        m.enabled = true;
    }
    state::save(&cfg)?;
    println!("sigmaos-mirror: mirror '{}' enabled", args[1]);
    Ok(())
}

fn cmd_disable(args: &[String]) -> Result<(), Box<dyn std::error::Error>> {
    if args.len() != 2 {
        eprintln!("sigmaos-mirror: usage: disable <id>");
        std::process::exit(2);
    }
    let mut cfg = state::load();
    if let Some(m) = cfg.mirrors.get_mut(&args[1]) {
        m.enabled = false;
    }
    state::save(&cfg)?;
    println!("sigmaos-mirror: mirror '{}' disabled", args[1]);
    Ok(())
}

fn cmd_remove(args: &[String]) -> Result<(), Box<dyn std::error::Error>> {
    if args.len() != 2 {
        eprintln!("sigmaos-mirror: usage: remove <id>");
        std::process::exit(2);
    }
    let mut cfg = state::load();
    cfg.mirrors.remove(&args[1]);
    state::save(&cfg)?;
    println!("sigmaos-mirror: mirror '{}' removed", args[1]);
    Ok(())
}

fn cmd_best() -> Result<(), Box<dyn std::error::Error>> {
    let cfg = state::load();
    match cfg.best() {
        Some(m) => {
            let latency = m
                .latency_ms
                .map(|l| format!("{}ms", l))
                .unwrap_or_else(|| "?ms".into());
            let throughput = m
                .throughput_kbps
                .map(|t| format!("{} KiB/s", t))
                .unwrap_or_else(|| "? KiB/s".into());
            println!("{} {} ({} | {})", m.id, m.url, latency, throughput);
        }
        None => println!("sigmaos-mirror: no mirrors configured"),
    }
    Ok(())
}

fn cmd_rank() -> Result<(), Box<dyn std::error::Error>> {
    let cfg = state::load();
    let home = home_country();
    for m in cfg.ranked_with_geo(&home) {
        let score = cfg.composite_score(m);
        let score_str = if score == u64::MAX {
            "unscored".to_string()
        } else {
            score.to_string()
        };
        println!(
            "{}: {} ({}ms, score {})",
            m.id,
            m.url,
            m.latency_ms
                .map(|l| l.to_string())
                .unwrap_or_else(|| "?".into()),
            score_str
        );
    }
    Ok(())
}

async fn cmd_probe(args: &[String]) -> Result<(), Box<dyn std::error::Error>> {
    let mut timeout_ms = 2000u64;
    let mut measure_throughput = false;
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--timeout" => {
                i += 1;
                if i >= args.len() {
                    return Err("sigmaos-mirror: --timeout requires a value".into());
                }
                timeout_ms = args[i]
                    .parse()
                    .map_err(|_| "sigmaos-mirror: --timeout must be a number")?;
            }
            "--throughput" => {
                measure_throughput = true;
            }
            _ => {}
        }
        i += 1;
    }

    let cfg = state::load();
    let probe_config = ProbeConfig {
        timeout_ms,
        parallelism: 8,
        measure_throughput,
    };

    let results = probe_all(&cfg, &probe_config).await;
    let count = results.len();
    let mut cfg = cfg;

    for (id, result) in results {
        cfg.set_probe_result(
            &id,
            result.latency_ms.unwrap_or(0),
            result.throughput_kbps,
            &result.probed_at,
        );
        // If latency_ms was None, clear it back
        if result.latency_ms.is_none() {
            if let Some(m) = cfg.mirrors.get_mut(&id) {
                m.latency_ms = None;
            }
        }
    }

    state::save(&cfg)?;
    println!("sigmaos-mirror: probed {} mirrors", count);
    Ok(())
}

async fn cmd_fetch(args: &[String]) -> Result<(), Box<dyn std::error::Error>> {
    let default_url = "https://repo.sigmaos.dev/mirrorlist".to_string();
    let mut url = default_url;
    let mut i = 1;
    while i < args.len() {
        if args[i] == "--url" {
            i += 1;
            if i >= args.len() {
                return Err("sigmaos-mirror: --url requires a value".into());
            }
            url = args[i].clone();
        }
        i += 1;
    }

    let mirrors = fetch_mirrorlist(&url, 10000).await.map_err(|e| {
        error!("sigmaos-mirror: fetch failed: {}", e);
        format!("sigmaos-mirror: {}", e)
    })?;

    let count = mirrors.len();
    let mut cfg = state::load();

    for fetched in mirrors {
        if let Some(existing) = cfg.mirrors.get_mut(&fetched.id) {
            // Preserve enabled flag and probe data, update url/country
            existing.url = fetched.url;
            existing.country = fetched.country;
        } else {
            let _ = cfg.add_mirror(Mirror {
                id: fetched.id,
                url: fetched.url,
                country: fetched.country,
                enabled: true,
                latency_ms: None,
                throughput_kbps: None,
                last_probed: None,
            });
        }
    }

    state::save(&cfg)?;
    println!("sigmaos-mirror: fetched {} mirrors", count);
    Ok(())
}

fn cmd_apply(args: &[String]) -> Result<(), Box<dyn std::error::Error>> {
    let default_path = PathBuf::from("/etc/pacman.d/sigmaos-mirrorlist");
    let mut pacman_conf = default_path;
    let mut i = 1;
    while i < args.len() {
        if args[i] == "--pacman-conf" {
            i += 1;
            if i >= args.len() {
                return Err("sigmaos-mirror: --pacman-conf requires a value".into());
            }
            pacman_conf = PathBuf::from(&args[i]);
        }
        i += 1;
    }

    let cfg = state::load();
    let home = home_country();
    let ranked: Vec<&Mirror> = cfg.ranked_with_geo(&home);
    let count = ranked.len();

    apply_mirrorlist(&ranked, &pacman_conf)?;
    println!(
        "sigmaos-mirror: wrote {} mirrors to {}",
        count,
        pacman_conf.display()
    );
    Ok(())
}
