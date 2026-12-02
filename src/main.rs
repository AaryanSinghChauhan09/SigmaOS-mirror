use std::env;
use std::fs;
use std::path::PathBuf;
fn state_path() -> PathBuf {
    dirs::state_dir()
        .map(|p| p.join("sigmaos/mirror.json"))
        .unwrap_or_else(|| PathBuf::from("/var/lib/sigmaos/mirror.json"))
}
fn load() -> sigmaos_mirror::MirrorConfig {
    let path = state_path();
    if path.exists() {
        sigmaos_mirror::MirrorConfig::from_json(&fs::read_to_string(&path).unwrap())
            .unwrap_or_else(|_| sigmaos_mirror::MirrorConfig::new())
    } else {
        sigmaos_mirror::MirrorConfig::new()
    }
}
fn save(cfg: &sigmaos_mirror::MirrorConfig) -> Result<(), Box<dyn std::error::Error>> {
    let path = state_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(&path, cfg.to_json()?)?;
    Ok(())
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.is_empty() {
        eprintln!("usage: sigmaos-mirror <command>\ncommands: add list enable disable remove best rank path");
        return Ok(());
    }
    match args[0].as_str() {
        "add" => {
            if args.len() < 5 {
                return Err("usage: sigmaos-mirror add <id> <url> <country> <enabled>".into());
            }
            let mut cfg = load();
            cfg.add_mirror(sigmaos_mirror::Mirror {
                id: args[1].clone(),
                url: args[2].clone(),
                country: args[3].clone(),
                enabled: args[4] == "true",
                latency_ms: None,
            })?;
            save(&cfg)?;
            println!("mirror '{}' added", args[1]);
        }
        "list" => {
            for mirror in load().list_mirrors() {
                println!(
                    "{}: {} ({}) {}",
                    mirror.id,
                    mirror.url,
                    mirror.country,
                    if mirror.enabled { "[enabled]" } else { "" }
                );
            }
        }
        "enable" => {
            if args.len() != 2 {
                return Err("usage: sigmaos-mirror enable <id>".into());
            }
            let mut cfg = load();
            if let Some(m) = cfg.mirrors.get_mut(&args[1]) {
                m.enabled = true;
            }
            save(&cfg)?;
            println!("mirror '{}' enabled", args[1]);
        }
        "disable" => {
            if args.len() != 2 {
                return Err("usage: sigmaos-mirror disable <id>".into());
            }
            let mut cfg = load();
            if let Some(m) = cfg.mirrors.get_mut(&args[1]) {
                m.enabled = false;
            }
            save(&cfg)?;
            println!("mirror '{}' disabled", args[1]);
        }
        "remove" => {
            if args.len() != 2 {
                return Err("usage: sigmaos-mirror remove <id>".into());
            }
            let mut cfg = load();
            cfg.mirrors.remove(&args[1]);
            save(&cfg)?;
            println!("mirror '{}' removed", args[1]);
        }
        "best" => {
            let cfg = load();
            match cfg.best() {
                Some(m) => println!(
                    "{} {} ({}ms)",
                    m.id,
                    m.url,
                    m.latency_ms
                        .map(|l| l.to_string())
                        .unwrap_or_else(|| "?".into())
                ),
                None => println!("no mirrors configured"),
            }
        }
        "rank" => {
            for m in load().ranked() {
                println!(
                    "{}: {} ({}ms)",
                    m.id,
                    m.url,
                    m.latency_ms
                        .map(|l| l.to_string())
                        .unwrap_or_else(|| "?".into())
                );
            }
        }
        "path" => println!("{}", state_path().display()),
        _ => return Err(format!("unknown command: {}", args[0]).into()),
    }
    Ok(())
}
