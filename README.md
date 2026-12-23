# SigmaOS-mirror

Mirror speed tester and automatic selector for SigmaOS. The component keeps
the list of package mirrors, measures how fast each reachable mirror answers,
ranks them with a composite latency/throughput score that prefers HTTPS and
the user's home country, and writes the ranked pacman mirrorlist that the
SigmaOS package tools consume.

## Overview

`sigmaos-mirror` is a Rust library crate (`sigmaos_mirror`) plus the
`sigmaos-mirror` CLI binary. It stores mirror metadata in
`$XDG_STATE_HOME/sigmaos/mirror.json` (mode `0600`, written atomically) and
generates `/etc/pacman.d/sigmaos-mirrorlist` (mode `0644`, written
atomically) when told to apply the current ranking.

## Build and test

```sh
cargo build
cargo test
cargo clippy --all-targets --all-features -- -D warnings
cargo fmt --check
```

Integration tests use an in-process mock HTTP server; no test touches the
network. CI runs the same gate set plus a `cargo audit` security job.

## Commands

| Command | Description |
|---|---|
| `add <id> <url> [country] [enabled]` | Add a mirror; `--country <CC>` and `--enabled <true\|false>` override the positionals. Country defaults to the locale-derived territory (`geo::home_country()`, `XX` when the locale carries none). |
| `list` | Print every mirror with country, enabled state, and — when probed — `[probed <ISO-8601>, score <value>]`. |
| `enable <id>` / `disable <id>` | Flip a mirror's enabled flag. |
| `remove <id>` | Drop a mirror from the state file. |
| `best` | Print exactly one line, the currently best mirror: `<id> <url> (<score>ms | <throughput> KiB/s)`. Prints `no mirrors configured` and exits 0 when nothing is enabled. |
| `rank` | Print every enabled mirror, best first, with the same metric suffix. |
| `path` | Print the state-file path in use. |
| `probe [--timeout <ms>] [--throughput]` | Probe every enabled mirror concurrently (default timeout 2000 ms, parallelism 8) and persist latency, optional throughput, and the probe timestamp. |
| `fetch [--url <URL>] [--timeout <ms>]` | Download a mirrorlist and upsert its mirrors, preserving each mirror's enabled flag and probe data. Default URL: `https://repo.sigmaos.dev/mirrorlist`. |
| `apply [--pacman-conf <path>]` | Write the ranked pacman mirrorlist; default destination `/etc/pacman.d/sigmaos-mirrorlist`. Requires root when writing under `/etc`. |

Exit codes: `0` success, `1` operational failure (message prefixed
`sigmaos-mirror: ` on stderr), `2` usage error (usage summary on stderr).
The binary never panics on user-supplied arguments.

### Examples

```sh
sigmaos-mirror add sigma-de https://de.example.com/ --country DE
sigmaos-mirror add sigma-us https://us.example.com/ US true
sigmaos-mirror probe --throughput
sigmaos-mirror best
sigmaos-mirror rank
sigmaos-mirror fetch --url https://repo.sigmaos.dev/mirrorlist
sigmaos-mirror apply
sigmaos-mirror path
```

## Environment variables

| Variable | Effect |
|---|---|
| `SIGMAOS_LOG` | `tracing` filter for stderr logging: `trace`, `debug`, `info`, `warn`, or `error`; defaults to `warn` and never panics on an invalid value. |
| `SIGMAOS_MIRROR_STATE` | Overrides the state-file path used by the CLI (used by tests and automation to isolate state). |

## State file and ranking

State lives at `$XDG_STATE_HOME/sigmaos/mirror.json` (falling back to
`$HOME/.local/state/sigmaos/mirror.json`), is created with mode `0600`, and is
replaced by an atomic rename. Each mirror records `id`, `url`, `country`,
`enabled`, `latency_ms`, `throughput_kbps`, and `last_probed`. Ranking prefers
reachable HTTPS mirrors, then reachable HTTP mirrors, then unprobed enabled
mirrors; inside a tier it orders by composite score, then home-country match,
then mirror id. See the wiki page
[Probe-Algorithm](https://github.com/AaryanSinghChauhan09/SigmaOS-mirror/wiki/Probe-Algorithm)
for the score formula and a worked example.

## Mirrorlist format

The fetched mirrorlist is plain text: blank lines and `#` comments are
skipped, and each data line is `<id> <url> <country>`, for example:

```
# SigmaOS mirrorlist
sigma-de https://de.example.com/ DE
sigma-us https://us.example.com/ US
```

Lines that cannot be parsed, or URLs that are not `http://`/`https://`, are
reported as warnings and skipped. Details live in
[Mirrorlist-Format](https://github.com/AaryanSinghChauhan09/SigmaOS-mirror/wiki/Mirrorlist-Format).

## Cross-component connections

- [SigmaOS-repo](https://github.com/AaryanSinghChauhan09/SigmaOS-repo) reads
  the generated `/etc/pacman.d/sigmaos-mirrorlist` through its pacman
  include directive.
- [SigmaOS-update-system](https://github.com/AaryanSinghChauhan09/SigmaOS-update-system) — SigmaOS rolling release update system — channel/pocket-based update manager
  runs `sigmaos-mirror probe` and `sigmaos-mirror apply` before updating.
- [SigmaOS-first-boot](https://github.com/AaryanSinghChauhan09/SigmaOS-first-boot) — Post-install first-boot wizard for SigmaOS
  runs `sigmaos-mirror fetch` and `sigmaos-mirror probe` on the first boot of
  a SigmaOS image.
- [SigmaOS-build-system](https://github.com/AaryanSinghChauhan09/SigmaOS-build-system) — SigmaOS package build system — build orchestration and packaging pipeline
  and [SigmaOS-ISO](https://github.com/AaryanSinghChauhan09/SigmaOS-ISO) read
  this repository's `COMPONENT.toml` dependency graph and bake the mirror
  selector into images.

The machine-readable contract, including `consumes`/`consumed_by`, lives in
`COMPONENT.toml`.

## Contributing and license

See `CONTRIBUTING.md` for the workflow, `SECURITY.md` for reporting
vulnerabilities, and `LICENSE` (GPL-3.0-or-later) for licensing terms.
Component documentation lives in the repository wiki; see
[Home](https://github.com/AaryanSinghChauhan09/SigmaOS-mirror/wiki/Home).

## What's next

- Declared next milestone: IPv6-aware probing and signed mirrorlist verification
- Harden edge cases, extend differential tests against the reference behavior, and wire the component into the ISO image / dependent suites.
- Agent entry points: `AGENTS.md` (rules), `STATUS.md` (current state + fleet connections), `COMPONENT.toml` (contract), `wiki/` (full docs).

## See Also

- [SigmaOS](https://github.com/AaryanSinghChauhan09/SigmaOS) — fleet connector & registry
- [SigmaOS-meta](https://github.com/AaryanSinghChauhan09/SigmaOS-meta) — fleet status & agent guide
- [SigmaOS-ISO](https://github.com/AaryanSinghChauhan09/SigmaOS-ISO) — bootable images + installers

## Depends on

- [SigmaOS-system](https://github.com/AaryanSinghChauhan09/SigmaOS-system) — Base system orchestration, process supervision, and resource management
