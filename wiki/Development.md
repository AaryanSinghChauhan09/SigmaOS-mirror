# Development

## Build & test

```sh
cargo build
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

The suite contains unit tests inside `src/`, integration tests in
`tests/integration.rs` (mock HTTP server, loopback only), and property tests in
`tests/prop_tests.rs` (256 cases per property). No test contacts the network;
set `SIGMAOS_LOG=error` to keep log noise out of test output.

## Contribution workflow

1. Fork the repository.
2. Create a branch for the new feature or fix.
3. Commit the change with `cargo fmt` and `cargo clippy -- -D warnings` clean,
   and the full test suite passing.
4. Open a pull request against `main`.
5. After review, merge into `main` and delete the feature branch.

SigmaOS uses a rolling-release model: `main` is always current, no version tags
are cut, and changes are recorded dated entries in `CHANGELOG.md`.

## AI-Agent Rules

### Principles upheld

- DRY, KISS, SOLID, Fail-Fast, Defensive-Programming, Atomic-Operations,
  Least-Privilege, Memory-Safety, Deterministic-Testing,
  Separation-of-Concerns, Single-Responsibility, Open-Closed,
  Pristine-Sources, Boy-Scout-Rule, Zero-One-Infinity, Race-Free-Design.
- Concrete manifestations in this component: `#![forbid(unsafe_code)]` at every
  crate root, no `unwrap()`/`expect()` on user-data paths, atomic
  temp-file-plus-rename writes, `0600` state and `0644` pacman outputs, and
  deterministic tie-breaking (geo, then mirror ID).

### Current status and test evidence

- Maturity: `implemented` (see `COMPONENT.toml`, version `0.2.0`).
- Test evidence: unit tests covering the data model, scoring, ranking tiers,
  and serialisation; integration tests covering probe latency, throughput,
  timeouts, fetch parsing, HTTP errors, and apply behaviour; five property
  tests (best-mirror invariants, secure preference, throughput scoring, JSON
  round-trip, CLI robustness) each running 256 cases.

### Known gaps

- Probes use IPv4/IPv6 whichever the resolver returns; there is no per-address
  family latency breakdown.
- Geographic preference is locale-derived, not DNS- or GeoIP-derived, so a
  user with a `C` locale gets no geographic preference.
- Fetched mirrorlists are not signature-verified; the transport is TLS only.
- Throughput measurement reads the full probe body rather than a bounded
  prefix, so very large `sigmaos.db` files inflate probe duration.

### Future-development guidance

- Keep every mutation flowing through `MirrorConfig` methods followed by
  `state::save`, so ranking and persistence stay single-sourced.
- Extend `Mirror` with new optional fields annotated `#[serde(default)]` and
  update the JSON round-trip property test in the same commit.
- When adding a subcommand, extend the usage string in `src/main.rs`, the
  README command table, the `COMPONENT.toml` capabilities list, and
  `wiki/Home.md` together.
- Integration tests must stay network-free: mock HTTP endpoints with the
  in-process mock server used by `tests/integration.rs`.

### Open-source inspiration

The concurrent probe approach and the rank-weighted mirror scoring follow the
patterns used by Debian's apt mirror-ranking tooling and the `netselect`
latency-selection algorithm. These projects are inspiration for internals only;
no user-facing output, help text, or generated file mentions them.

## Cross-component integration steps

Downstream components integrate by invoking the CLI:

- `SigmaOS-update-system` — run `sigmaos-mirror probe` followed by
  `sigmaos-mirror apply` before refreshing package databases.
- `SigmaOS-first-boot` — run `sigmaos-mirror fetch`, then
  `sigmaos-mirror probe`, then `sigmaos-mirror apply` during first-boot
  provisioning.
- `SigmaOS-repo` — include the generated file with
  `Include = /etc/pacman.d/sigmaos-mirrorlist`.
