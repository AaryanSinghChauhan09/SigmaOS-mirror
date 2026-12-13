# Development

How to build, test, and extend SigmaOS-mirror.

## Build

```sh
cargo build
```

## Test

```sh
cargo test
cargo clippy --all-targets --all-features -- -D warnings
cargo fmt --check
```

The suite contains unit tests inside `src/`, mock-HTTP integration tests in
`tests/integration.rs`, and property tests in `tests/prop_tests.rs` (five
properties, each at 256 cases). Integration tests run a `mockito` server on
loopback only; no test performs a real network request. Set `SIGMAOS_LOG` to
`error` to silence log noise while iterating.

## Contribution workflow

1. Fork or branch from `main` for a tested change.
2. Add or update tests following the arrange-act-assert pattern.
3. Run the build/test gates above and keep them green.
4. Open a pull request against `main`; merge after review, then delete the
   feature branch. SigmaOS uses a single rolling `main` branch and creates no
   version tags or GitHub releases.
5. Update `CHANGELOG.md`, the relevant wiki page, and `COMPONENT.toml`
   (version, commands, maturity) in the same commit as any behaviour change.

## AI-Agent Rules

### Principles upheld

`#![forbid(unsafe_code)]` at every crate root; DRY/KISS/SOLID; typed errors
with fail-fast propagation and no `unwrap`/`expect` on user-data paths;
atomic writes with least-privilege file modes; deterministic ordering
(geo tie-break, then mirror id); environment-variable overrides for external
behaviour (`SIGMAOS_LOG`, `SIGMAOS_MIRROR_STATE`); SigmaOS identity only in
user-facing output; GPL-3.0-or-later licensing.

### Current status

Maturity: implemented (`COMPONENT.toml` `[maturity]`). Test evidence at the
time of writing: 42 tests green — 28 unit tests (including the seven
pre-existing ranking/model tests, unmodified), 9 mock-server integration
tests, and 5 property tests run at 256 cases each; `cargo fmt --check`,
`cargo clippy --all-targets --all-features -- -D warnings`, `cargo build`,
and `cargo test` all pass locally and in the repository CI workflow, which
also runs a `cargo audit` security job.

### Known gaps

- Probing does not distinguish IPv4 from IPv6 paths, so a mirror reachable
  only over IPv6 cannot be ranked separately.
- Geographic preference uses locale territory only; no DNS or GeoIP lookup
  refines the home country.
- Fetched mirrorlists are not signed or checksum-verified.
- Throughput measurement downloads `sigmaos.db` once; no multi-sample
  averaging is performed.
- Downstream components (`SigmaOS-update-system`, `SigmaOS-first-boot`) still
  need to schedule `sigmaos-mirror probe` and `sigmaos-mirror apply`; track
  that work in their repositories using the integration steps documented
  here and in [Architecture](Architecture.md).

### Future-development guidance

Extend the crate module-by-module: probe behaviour changes belong in
`src/probe.rs`, ranking changes in `src/lib.rs` (`composite_score`,
`ranked_with_geo`), persistence changes in `src/state.rs`, and pacman output
changes in `src/apply.rs`. Keep the CLI a thin dispatcher that maps typed
errors to exit codes 1 (operational) and 2 (usage). Every new module,
subcommand, or data-model field must land with tests plus matching updates to
`CHANGELOG.md`, this wiki, `README.md`, and `COMPONENT.toml` in the same
commit. Never add release tags; the rolling-release model keeps `main`
current.

### Open-source inspiration

The probe-and-rank design borrows concurrency and mirror-scoring patterns
from mature community mirror tooling: weighted rank scoring from apt-style
mirror ranking, and parallel timeout-bounded probing from
netselect-flavoured mirror testers. Those inspirations inform internal design
only; user-facing output and generated files identify themselves solely as
SigmaOS.
