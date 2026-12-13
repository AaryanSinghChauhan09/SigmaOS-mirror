# Changelog

SigmaOS uses a rolling-release model; no version tags are created on GitHub.
HEAD of `main` is always current, and entries below are dated by ISO-8601
date. This project adheres to
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) semantics.

## [Unreleased]

## [0.2.0] - 2026-12-13
### Added
- `probe` module: concurrent HEAD-based latency probing with a configurable
  timeout and parallelism cap, plus optional timed-GET throughput measurement
  (`sigmaos-mirror probe [--timeout <ms>] [--throughput]`).
- `fetch` module: mirrorlist download and `<id> <url> <country>` parsing with
  warn-and-continue handling of unparseable lines
  (`sigmaos-mirror fetch [--url <URL>] [--timeout <ms>]`).
- `apply` module: atomic generation of the pacman-compatible
  `/etc/pacman.d/sigmaos-mirrorlist` file with a generated header and ranked
  `Server =` lines (`sigmaos-mirror apply [--pacman-conf <path>]`).
- `geo` module: home-country detection from `$LANG` with an
  `/etc/locale.conf` fallback, used for ranking tie-breaks.
- `state` module: atomic state-file persistence (temp file plus rename) with
  mode `0600` and corrupt-file tolerance.
- Composite ranking: `MirrorConfig::composite_score`,
  `MirrorConfig::ranked_with_geo`, and `MirrorConfig::set_probe_result`, plus
  `Mirror.throughput_kbps` and `Mirror.last_probed` fields (serde-defaulted so
  older state files keep parsing).
- Structured `tracing` logging controlled by `SIGMAOS_LOG` (default `warn`),
  written to stderr; probe results log one line per mirror.
- Exit-code contract: operational failures exit 1 with a
  `sigmaos-mirror: `-prefixed message, usage errors exit 2 with the usage
  summary; no panics on user-supplied input.
- CLI `add --country/--enabled` flags with a locale-derived country default
  (`geo::home_country()`, `"XX"` when the locale carries no territory), and `list`
  output that appends `[probed <timestamp>, score <value>]` when probe data
  exists.
- Mock-HTTP integration tests (probe latency, throughput, unreachable
  mirror, fetch upsert and HTTP failure, apply output and permissions, CLI
  default country and exit codes) plus five property tests run at 256 cases.
- CI workflow gains a `cargo audit` security job and runs the Rust gate set
  (fmt, clippy with warnings denied, build, tests) with `SIGMAOS_LOG=error`.
- Wiki pages: `Home`, `Architecture`, `Development`, `Probe-Algorithm`,
  `Mirrorlist-Format`, and `Changelog`.

## [0.1.0] - 2026-12-02
### Added
- Initial SigmaOS SigmaOS-mirror component
