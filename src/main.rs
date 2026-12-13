#![forbid(unsafe_code)]

use sigmaos_mirror::fetch::DEFAULT_MIRRORLIST_URL;
use sigmaos_mirror::probe::{probe_all, ProbeConfig};
use sigmaos_mirror::{apply, fetch, geo, state, Mirror, MirrorConfig};
use std::env;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use tracing_subscriber::EnvFilter;

const USAGE: &str = "usage: sigmaos-mirror <command> [args]
commands:
  add <id> <url> [country] [enabled] [--country <CC>] [--enabled <true|false>]
  list
  enable <id>
  disable <id>
  remove <id>
  best
  rank
  path
  probe [--timeout <ms>] [--throughput]
  fetch [--url <URL>] [--timeout <ms>]
  apply [--pacman-conf <path>]";

const DEFAULT_FETCH_TIMEOUT_MS: u64 = 10_000;
const DEFAULT_PACMAN_MIRRORLIST: &str = "/etc/pacman.d/sigmaos-mirrorlist";

fn usage() -> ExitCode {
    eprintln!("{USAGE}");
    ExitCode::from(2)
}

fn operational(message: impl std::fmt::Display) -> ExitCode {
    eprintln!("sigmaos-mirror: {message}");
    ExitCode::from(1)
}

/// One CLI flag: its name and whether it takes a value.
type FlagSpec = (&'static str, bool);

/// Result of splitting CLI tokens into positionals and options.
struct ParsedArgs {
    positionals: Vec<String>,
    options: Vec<(String, String)>,
}

/// Split the tokens after the subcommand into positional values and
/// `--flag value` options. Returns an error string for malformed input.
fn parse_args(tokens: &[String], flags: &[FlagSpec]) -> Result<ParsedArgs, String> {
    let mut parsed = ParsedArgs {
        positionals: Vec::new(),
        options: Vec::new(),
    };
    let mut index = 0;
    while index < tokens.len() {
        let token = tokens[index].as_str();
        if let Some(flag) = token.strip_prefix("--") {
            let Some((name, takes_value)) = flags.iter().find(|(known, _)| *known == flag) else {
                return Err(format!("unknown option: {token}"));
            };
            if !takes_value {
                parsed.options.push((name.to_string(), "true".to_string()));
                index += 1;
                continue;
            }
            let Some(value) = tokens.get(index + 1) else {
                return Err(format!("option {token} requires a value"));
            };
            parsed.options.push((name.to_string(), value.clone()));
            index += 2;
            continue;
        }
        parsed.positionals.push(token.to_string());
        index += 1;
    }
    Ok(parsed)
}

fn option<'a>(options: &'a [(String, String)], name: &str) -> Option<&'a str> {
    options
        .iter()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.as_str())
}

fn has_option(options: &[(String, String)], name: &str) -> bool {
    options.iter().any(|(key, _)| key == name)
}

fn metrics_suffix(cfg: &MirrorConfig, mirror: &Mirror) -> String {
    let score = cfg.composite_score(mirror);
    match (mirror.latency_ms, mirror.throughput_kbps) {
        (_, Some(throughput)) => format!("({score}ms | {throughput} KiB/s)"),
        (Some(_), None) => format!("({score}ms)"),
        (None, None) => "(unprobed)".to_string(),
    }
}

#[tokio::main]
async fn main() -> ExitCode {
    let filter = EnvFilter::try_from_env("SIGMAOS_LOG").unwrap_or_else(|_| EnvFilter::new("warn"));
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(false)
        .with_writer(std::io::stderr)
        .init();
    let args: Vec<String> = env::args().skip(1).collect();
    if args.is_empty() {
        return usage();
    }
    let subcommand = args[0].clone();
    let tokens = &args[1..];
    match subcommand.as_str() {
        "add" => cmd_add(tokens),
        "list" => {
            let cfg = state::load();
            for mirror in cfg.list_mirrors() {
                let mut line = format!(
                    "{}: {} ({}) {}",
                    mirror.id,
                    mirror.url,
                    mirror.country,
                    if mirror.enabled { "[enabled]" } else { "" }
                );
                if mirror.latency_ms.is_some() {
                    line.push_str(&format!(
                        " [probed {}, score {}]",
                        mirror.last_probed.as_deref().unwrap_or("unknown"),
                        cfg.composite_score(mirror)
                    ));
                }
                println!("{line}");
            }
            ExitCode::SUCCESS
        }
        "enable" | "disable" | "remove" => cmd_mutate(&subcommand, tokens),
        "best" => {
            let cfg = state::load();
            match cfg.best() {
                Some(mirror) => {
                    println!(
                        "{} {} {}",
                        mirror.id,
                        mirror.url,
                        metrics_suffix(&cfg, mirror)
                    );
                    ExitCode::SUCCESS
                }
                None => {
                    println!("no mirrors configured");
                    ExitCode::SUCCESS
                }
            }
        }
        "rank" => {
            let cfg = state::load();
            for mirror in cfg.ranked_with_geo(&geo::home_country()) {
                println!(
                    "{}: {} {}",
                    mirror.id,
                    mirror.url,
                    metrics_suffix(&cfg, mirror)
                );
            }
            ExitCode::SUCCESS
        }
        "path" => {
            println!("{}", state::state_path().display());
            ExitCode::SUCCESS
        }
        "probe" => cmd_probe(tokens).await,
        "fetch" => cmd_fetch(tokens).await,
        "apply" => cmd_apply(tokens),
        other => {
            eprintln!("sigmaos-mirror: unknown command: {other}");
            usage()
        }
    }
}

fn cmd_add(tokens: &[String]) -> ExitCode {
    let parsed = match parse_args(tokens, &[("country", true), ("enabled", true)]) {
        Ok(parsed) => parsed,
        Err(err) => {
            eprintln!("sigmaos-mirror: {err}");
            return usage();
        }
    };
    let ParsedArgs {
        positionals,
        options,
    } = parsed;
    if positionals.len() < 2 {
        return usage();
    }
    let id = positionals[0].clone();
    let url = positionals[1].clone();
    let mut country = positionals
        .get(2)
        .cloned()
        .unwrap_or_else(|| "XX".to_string());
    let mut enabled = positionals.get(3).map(|v| v == "true").unwrap_or(true);
    if let Some(flag_country) = option(&options, "country") {
        country = flag_country.to_string();
    }
    if let Some(flag_enabled) = option(&options, "enabled") {
        match flag_enabled {
            "true" => enabled = true,
            "false" => enabled = false,
            _ => {
                eprintln!("sigmaos-mirror: --enabled must be true or false");
                return usage();
            }
        }
    }
    let mut cfg = state::load();
    let mirror = Mirror {
        id: id.clone(),
        url,
        country,
        enabled,
        latency_ms: None,
        throughput_kbps: None,
        last_probed: None,
    };
    if let Err(err) = cfg.add_mirror(mirror) {
        return operational(err);
    }
    if let Err(err) = state::save(&cfg) {
        return operational(format!("state save failed: {err}"));
    }
    println!("mirror '{id}' added");
    ExitCode::SUCCESS
}

fn cmd_mutate(subcommand: &str, tokens: &[String]) -> ExitCode {
    if tokens.len() != 1 || tokens[0].starts_with("--") {
        return usage();
    }
    let id = tokens[0].clone();
    let mut cfg = state::load();
    match subcommand {
        "enable" => {
            if let Some(mirror) = cfg.mirrors.get_mut(&id) {
                mirror.enabled = true;
            }
        }
        "disable" => {
            if let Some(mirror) = cfg.mirrors.get_mut(&id) {
                mirror.enabled = false;
            }
        }
        "remove" => {
            cfg.mirrors.remove(&id);
        }
        _ => {}
    }
    if let Err(err) = state::save(&cfg) {
        return operational(format!("state save failed: {err}"));
    }
    match subcommand {
        "enable" => println!("mirror '{id}' enabled"),
        "disable" => println!("mirror '{id}' disabled"),
        "remove" => println!("mirror '{id}' removed"),
        _ => {}
    }
    ExitCode::SUCCESS
}

async fn cmd_probe(tokens: &[String]) -> ExitCode {
    let parsed = match parse_args(tokens, &[("timeout", true), ("throughput", false)]) {
        Ok(parsed) => parsed,
        Err(err) => {
            eprintln!("sigmaos-mirror: {err}");
            return usage();
        }
    };
    let ParsedArgs { options, .. } = parsed;
    let mut probe_config = ProbeConfig::default();
    if let Some(value) = option(&options, "timeout") {
        match value.parse::<u64>() {
            Ok(timeout_ms) => probe_config.timeout_ms = timeout_ms,
            Err(_) => {
                eprintln!("sigmaos-mirror: --timeout must be a number of milliseconds");
                return usage();
            }
        }
    }
    probe_config.measure_throughput = has_option(&options, "throughput");
    let cfg = state::load();
    let results = probe_all(&cfg, &probe_config).await;
    let mut cfg = cfg;
    for (id, result) in results.iter() {
        match result.latency_ms {
            Some(latency_ms) => {
                cfg.set_probe_result(id, latency_ms, result.throughput_kbps, &result.probed_at);
            }
            None => {
                cfg.clear_probe_result(id, &result.probed_at);
            }
        }
    }
    if let Err(err) = state::save(&cfg) {
        return operational(format!("state save failed: {err}"));
    }
    println!("probed {} mirrors", results.len());
    ExitCode::SUCCESS
}

async fn cmd_fetch(tokens: &[String]) -> ExitCode {
    let parsed = match parse_args(tokens, &[("url", true), ("timeout", true)]) {
        Ok(parsed) => parsed,
        Err(err) => {
            eprintln!("sigmaos-mirror: {err}");
            return usage();
        }
    };
    let ParsedArgs { options, .. } = parsed;
    let url = option(&options, "url")
        .map(str::to_string)
        .unwrap_or_else(|| DEFAULT_MIRRORLIST_URL.to_string());
    let timeout_ms = option(&options, "timeout")
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(DEFAULT_FETCH_TIMEOUT_MS);
    let mut cfg = state::load();
    let fetched = match fetch::fetch_mirrorlist(&url, timeout_ms).await {
        Ok(fetched) => fetched,
        Err(err) => return operational(err),
    };
    let applied = cfg.upsert_fetched(&fetched);
    if let Err(err) = state::save(&cfg) {
        return operational(format!("state save failed: {err}"));
    }
    println!("fetched {applied} mirrors");
    ExitCode::SUCCESS
}

fn cmd_apply(tokens: &[String]) -> ExitCode {
    let parsed = match parse_args(tokens, &[("pacman-conf", true)]) {
        Ok(parsed) => parsed,
        Err(err) => {
            eprintln!("sigmaos-mirror: {err}");
            return usage();
        }
    };
    let ParsedArgs { options, .. } = parsed;
    let dest: PathBuf = option(&options, "pacman-conf")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(DEFAULT_PACMAN_MIRRORLIST));
    let cfg = state::load();
    let ranked = cfg.ranked_with_geo(&geo::home_country());
    let dest_path: &Path = dest.as_path();
    if let Err(err) = apply::apply_mirrorlist(&ranked, dest_path) {
        return operational(err);
    }
    println!("wrote {} mirrors to {}", ranked.len(), dest.display());
    ExitCode::SUCCESS
}
