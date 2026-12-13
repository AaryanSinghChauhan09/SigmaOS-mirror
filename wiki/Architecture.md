# Architecture

SigmaOS-mirror is a Rust library crate (`sigmaos_mirror`) plus the
`sigmaos-mirror` CLI binary. The library owns the data model, ranking, and
side effects; the binary owns argument parsing, logging setup, and exit-code
mapping.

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

## Data flow

1. `fetch` downloads a mirrorlist (`https://repo.sigmaos.dev/mirrorlist` by
   default), parses `<id> <url> <country>` lines, and the CLI upserts the
   parsed mirrors into the in-memory `MirrorConfig`.
2. `state` loads the persisted `MirrorConfig` from
   `$XDG_STATE_HOME/sigmaos/mirror.json`; a missing file yields an empty
   config and a corrupt file yields a warning plus an empty config without
   being overwritten until the next mutating command.
3. `probe` measures each enabled mirror concurrently — a HEAD request against
   `<url>/sigmaos.db` (falling back to `<url>/` on 404) for latency, plus an
   optional timed GET for throughput — and the CLI records the results via
   `set_probe_result`/`clear_probe_result`.
4. `geo` derives the home country from `$LANG` (fallback
   `/etc/locale.conf`, else `XX`) so ranking can break ties locally.
5. `apply` writes the ranked mirrors as `Server = <url>` lines under a
   generated header, atomically and with mode `0644`, so pacman never reads a
   partial file.
6. `state::save` persists the config atomically with mode `0600`.

## Cross-component relationships

```mermaid
graph LR
    MIRROR["SigmaOS-mirror"]
    REPO["SigmaOS-repo"]
    UPDATE["SigmaOS-update-system"]
    FIRSTBOOT["SigmaOS-first-boot"]
    BUILD["SigmaOS-build-system"]
    ISO["SigmaOS-ISO"]

    MIRROR -->|writes sigmaos-mirrorlist| REPO
    UPDATE -->|calls probe + apply before update| MIRROR
    FIRSTBOOT -->|calls fetch + probe on first run| MIRROR
    BUILD -->|reads COMPONENT.toml dep graph| MIRROR
    ISO -->|bakes mirror selector into images| MIRROR
```

`SigmaOS-repo` and `SigmaOS-update-system` must reference the file this
component generates with the pacman include directive:

```
Include = /etc/pacman.d/sigmaos-mirrorlist
```

That exact line is the integration contract for both downstream components;
it matches the `[sigmaos]` repository block documented in `SigmaOS-repo`.

## File permissions

| Path | Mode | Written by |
|---|---|---|
| `$XDG_STATE_HOME/sigmaos/mirror.json` | `0600` | `state::save_at` (temp sibling plus rename) |
| `/etc/pacman.d/sigmaos-mirrorlist` | `0644` | `apply::apply_mirrorlist` (temp sibling plus rename) |

Both writers create parent directories as needed and never leave a `.tmp`
sibling behind on success. Writing under `/etc` requires an effective UID of
0 and fails with `ApplyError::PermissionDenied` otherwise.

## State-file schema

```json
{
  "mirrors": {
    "sigma-de": {
      "id": "sigma-de",
      "url": "https://de.mirror.sigmaos.dev/",
      "country": "DE",
      "enabled": true,
      "latency_ms": 18,
      "throughput_kbps": 12400,
      "last_probed": "2026-12-13T10:04:33Z"
    }
  }
}
```

`throughput_kbps` and `last_probed` are serde-defaulted, so state files
written by earlier versions of the component keep deserializing.

## Design decisions

- Concurrent probing uses `tokio` tasks capped by a `tokio::sync::Semaphore`
  (default 8 in flight), so probe time tracks the slowest mirror rather than
  the sum of all timeouts.
- HTTP uses `reqwest` with rustls TLS, so the dependency tree carries no
  vendored OpenSSL build.
- Atomic writes (temp sibling plus `rename`) keep concurrent pacman runs from
  observing partial files, and fixed modes (`0600`/`0644`) satisfy the
  least-privilege and readable-system-config rules respectively.
- Errors are typed (`MirrorError`, `FetchError`, `ApplyError`) and mapped by
  the CLI to exit code 1 with a `sigmaos-mirror: `-prefixed stderr message;
  usage problems print the usage summary and exit 2. No code path panics on
  user-supplied input.
