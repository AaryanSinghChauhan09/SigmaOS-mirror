# Changelog

SigmaOS uses a rolling-release model; no version tags are created on GitHub.

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.2.0] - 2026-12-12

### Added

- `probe` module (`src/probe.rs`): concurrent latency probing of every enabled
  mirror with a configurable timeout and parallelism cap, plus optional
  throughput measurement via a timed GET of `sigmaos.db`.
- Throughput measurement: `--throughput` flag on `probe` records download
  speed in KiB/s per mirror.
- `fetch` module (`src/fetch.rs`): downloads and parses a mirrorlist
  (`<id> <url> <country>` lines) and upserts mirrors while preserving existing
  `enabled` flags and probe data.
- `apply` module (`src/apply.rs`): writes the ranked pacman mirrorlist
  (`Server =` lines) atomically with mode `0644`, requiring root for targets
  under `/etc`.
- `geo` module (`src/geo.rs`): derives the home country from `$LANG` with an
  `/etc/locale.conf` fallback, used for geographic tie-breaking.
- `state` module (`src/state.rs`): atomic (temp file + rename) persistence of
  the state file with mode `0600`.
- Composite mirror scoring (30% latency rank + 70% throughput rank) with
  three-tier ranking and geographic/alphabetical tie-breaks.
- Structured logging via `tracing`, controlled by the `SIGMAOS_LOG`
  environment variable.
- CLI subcommands `probe`, `fetch`, and `apply`; `add` now accepts
  `--country <CC>` and `list` shows probe timestamps and scores.
- Integration tests using an in-process mock HTTP server and property tests
  (5 properties, 256 cases each).
- CI workflow with fmt, clippy, build, test, and security-audit jobs.
- GitHub wiki (`wiki/`) covering architecture, development, the probe
  algorithm, and the mirrorlist format.
- `COMPONENT.toml` updated with capabilities, principles, maturity, and the
  cross-component dependency graph.

### Changed

- `Mirror` model extended with `throughput_kbps` and `last_probed` fields
  (both `#[serde(default)]`, so existing state files still deserialize).
- `best()` now ranks through the geo-aware composite scoring path.

## [0.1.0] - 2026-12-02

### Added

- Initial SigmaOS SigmaOS-mirror component
