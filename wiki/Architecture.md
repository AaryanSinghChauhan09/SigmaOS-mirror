# Architecture

## Module map

```mermaid
graph TD
    CLI["sigmaos-mirror CLI\n(src/main.rs)"]
    LIB["sigmaos_mirror library\n(src/lib.rs)"]
    PROBE["probe module\n(src/probe.rs)"]
    FETCH["fetch module\n(src/fetch.rs)"]
    APPLY["apply module\n(src/apply.rs)"]
    STATE["state module\n(src/state.rs)"]
    GEO["geo module\n(src/geo.rs)"]
    LOG["tracing subscriber\n(SIGMAOS_LOG env)"]

    CLI --> LIB
    LIB --> PROBE
    LIB --> FETCH
    LIB --> APPLY
    LIB --> STATE
    LIB --> GEO
    CLI --> LOG
    PROBE -->|updates latency_ms, throughput_kbps, last_probed| STATE
    FETCH -->|upserts Mirror records| STATE
    APPLY -->|reads ranked mirrors| LIB
    APPLY -->|writes Server = lines| FS["/etc/pacman.d/sigmaos-mirrorlist\n(mode 0644)"]
    STATE -->|reads/writes atomically| JSON["$XDG_STATE_HOME/sigmaos/mirror.json\n(mode 0600)"]
```

## Cross-component relationships

```mermaid
graph LR
    MIRROR["SigmaOS-mirror"]
    REPO["SigmaOS-repo"]
    UPDATE["SigmaOS-update-system"]
    FIRSTBOOT["SigmaOS-first-boot"]
    BUILD["SigmaOS-build-system"]

    MIRROR -->|writes sigmaos-mirrorlist| REPO
    UPDATE -->|calls probe + apply before update| MIRROR
    FIRSTBOOT -->|calls fetch + probe on first run| MIRROR
    BUILD -->|reads COMPONENT.toml dep graph| MIRROR
```

Downstream components must reference the generated include file with exactly:

```
Include = /etc/pacman.d/sigmaos-mirrorlist
```

`SigmaOS-repo` and `SigmaOS-update-system` embed that line in their pacman
configuration so both consume the ranked mirrorlist this component writes.

## Module descriptions

- **`src/lib.rs`** — the `Mirror` and `MirrorConfig` data model plus the
  selection logic: `add_mirror` validation, `set_probe_result`,
  `composite_score`, `ranked_with_geo`, `ranked`, and `best`.
- **`src/probe.rs`** — concurrent probing. A `tokio::sync::Semaphore` caps the
  number of in-flight requests at `parallelism`; each mirror is probed as its
  own spawned task and results are merged into a `Vec<(String, ProbeResult)>`.
- **`src/fetch.rs`** — downloads a mirrorlist with `reqwest`, validates each
  line's field count and URL scheme, and returns `FetchedMirror` records.
- **`src/apply.rs`** — renders the pacman include file and replaces it
  atomically; refuses to write under `/etc` as a non-root user.
- **`src/state.rs`** — resolves the state-file path and performs atomic saves
  with restrictive permissions.
- **`src/geo.rs`** — parses the territory segment of `$LANG`
  (e.g. `en_GB.UTF-8` → `GB`), falling back to `/etc/locale.conf`, and returns
  `"XX"` when neither yields a country code.
- **`src/main.rs`** — argument parsing and subcommand dispatch; owns the
  `tracing` subscriber initialisation.

## File permissions

| File | Mode | Written by |
|---|---|---|
| `$XDG_STATE_HOME/sigmaos/mirror.json` | `0600` | `state::save` |
| `/etc/pacman.d/sigmaos-mirrorlist` | `0644` | `apply::apply_mirrorlist` |

## State-file schema

```json
{
  "mirrors": {
    "sig-de": {
      "id": "sig-de",
      "url": "https://de.mirror.sigmaos.dev/",
      "country": "DE",
      "enabled": true,
      "latency_ms": 18,
      "throughput_kbps": 12400,
      "last_probed": "2026-12-12T10:04:33Z"
    }
  }
}
```

All probe-derived fields are optional (`#[serde(default)]`), so state files
written by version 0.1.0 deserialize without error.

## Design decisions

- Atomic writes (temp sibling + `rename`) for both the state file and the
  pacman mirrorlist so readers never observe partial files.
- `reqwest` with `rustls-tls` only, keeping the dependency tree free of
  vendored OpenSSL builds.
- Locale-based geo detection instead of a GeoIP database: no network round
  trip, no additional data files.
- Three-tier ranking (reachable HTTPS → reachable HTTP → unprobed enabled)
  so a TLS mirror always wins over an equally fast plaintext mirror while an
  unprobed mirror never leaves pacman without a usable server.
