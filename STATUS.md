# SigmaOS-mirror — Status, Connections & AI Agent Development Rules

> **Last Inspected:** 2026-12-13 | **Component ID:** `sigmaos-mirror` | **License:** `GPL-3.0-or-later`

## 1. Current Working Status

- **Description:** Mirror speed tester and automatic selector for SigmaOS
- **Working State:** **Implemented & Tested**
- **Component Metadata:** Name `sigmaos-mirror` · Version `0.2.0` · Kind `component` · Category `package-management`
- **Declared Maturity:** `implemented` | **Active Registry (`COMPONENTS-ACTIVE.toml`):** No
- **Test Evidence:** 42 tests green (28 unit incl. the 7 pre-existing unmodified, 9 integration, 5 property tests at 256 cases); fmt/clippy/build/test gates pass
- **Next Milestone:** IPv6-aware probing and signed mirrorlist verification
- **Primary Language & Build:** `Rust` (`Cargo.toml`)
- **Codebase Footprint:** 8 Rust source file(s) (lib, main, geo, state, probe, fetch, apply), 6 dedicated test file(s) (unit modules plus `tests/integration.rs` and `tests/prop_tests.rs`), Unit/Inline Tests: Yes
- **Rust Safety Guard:** Yes (`#![forbid(unsafe_code)]` present)
- **Cargo Crates:** `dirs`, `serde`, `serde_json`, `tokio`, `reqwest`, `tracing`, `tracing-subscriber`, `nix` (dev: `proptest`, `mockito`)
- **CI Workflows:** `arm-mirror-check.yml`, `arm-staging.yml`, `ci.yml`
- **Git State:** Branch `main` · Remote `https://github.com/AaryanSinghChauhan09/SigmaOS-mirror.git` · Last Commit: `9d6191e (2026-12-07) ci: replace vacuous python-scaffold workflow with Rust component CI` · Dirty Paths: 2

## 2. Connection Status (SigmaOS Fleet Interconnectivity)

- **Provides:** ranked pacman mirrorlist (/etc/pacman.d/sigmaos-mirrorlist) and the sigmaos-mirror CLI command contract
- **Consolidation / Suite Status:** Standalone (not part of a consolidated suite in `CONSOLIDATION.toml`)
- **Fleet Control Plane (`SigmaOS`):** `tools-sigmaos.sh` Present · `AGENTS.md` Present · `COMPONENTS.toml` Registered
- **GitHub Wiki Staging (`wiki/`):** Present & Clean
- **Reverse Dependents (5):** `SigmaOS-update-system`, `SigmaOS-repo`, `SigmaOS-first-boot`, `SigmaOS-build-system`, `SigmaOS-ISO`
- **Declared Dependencies (1, 0 unresolved):**
- `SigmaOS-system` -> Resolved to sibling `SigmaOS-system` (Maturity: `Implemented`, LOC: 535)

## 3. AI Agent Rules for Future Development

### 3.1 Core SigmaOS Engineering Rules (Mandatory)

- **No Demo & No Stub:** Every scaffold or placeholder must be upgraded to real, tested, production-ready code. Never leave `todo!()`, `unimplemented!()`, or dummy outputs.
- **SigmaOS Identity Only:** Shipped code, comments, UI strings, and docs must carry SigmaOS identity only — never reference upstream/external project names in shipped code or UI.
- **Verification Gate:** Before marking any change done:
  - Enforce `#![forbid(unsafe_code)]` in crate root (`src/lib.rs` / `src/main.rs`).
  - Run `cargo fmt --all -- --check`, `cargo clippy --all-targets --all-features -- -D warnings`, `cargo build`, and `cargo test`.
- **Testing Standard (AAA + FIRST):** Write Fast, Isolated, Repeatable, Self-Validating, Timely tests using Arrange-Act-Assert, including deterministic failure-path tests.
- **Security & Git Hygiene:** Single `main` branch (feature branches only for tested work, merged after tests pass). Never commit secrets/keys/tokens; use env vars or SigmaOS secret manager. Maintain `GPL-3.0-or-later` licensing and SOLID/DRY/KISS/YAGNI principles.
- **Registry Sync:** Keep `COMPONENT.toml` truthful and run `make verify` in `SigmaOS` when changing `[contract]` `provides` or `depends_on`.

### 3.2 Domain-Specific Rules (Developer Tools, CLI, VCS, Testing & Documentation)

Architectural and reliability patterns inspired by mature open-source components in this domain:

- **Comparable Open-Source Inspirations:** ripgrep & fd (parallel traversal & zero-alloc streaming); git & Jujutsu (content-addressed history & clean CLI UX); cargo-nextest & git-cliff (structured test/changelog automation).

- Provide fast startup, deterministic exit codes, and both human-readable and `--json` machine-readable output.
- Stream large files/directories incrementally without loading unbounded buffers into RAM.
- Follow Unix composability: read stdin/write stdout cleanly, errors to stderr, no unexpected side effects.
- Test CLI flag parsing, invalid arguments, and non-zero exit codes using AAA unit/integration tests.

## 4. Future Development Plan (Open-Source Inspired Roadmap)

### 4.1 Immediate Actions (Stabilize & Verify)

- [ ] Maintain `cargo test` / CI green status and keep `COMPONENT.toml` & `wiki/` synced with fleet changes.

### 4.1a Debian-Edition Readiness

- [ ] On Debian targets mirror selection must read deb822 `.sources` /
      `deb.debian.org` + `security.debian.org` + `trixie-sigmaos` overlay
      (`SIGMAOS_DEB_REPO_URL`); snapshot pinning via `snapshot.debian.org`
      when `SIGMAOS_DEBIAN_SNAPSHOT` is set.
- [ ] Never emit pacman-only logic on the Debian path; keep backend
      selection explicit per track.

### 4.2 Architecture & Feature Roadmap (Developer Tools, CLI, VCS, Testing & Documentation)

1. Standardize `--json` + human CLI output, deterministic exit codes, and streaming zero-alloc I/O (ripgrep/git-cliff pattern).
2. Add comprehensive CLI integration tests covering invalid flags, stdin/stdout pipes, and non-zero failure paths.
3. Publish shell completions, manpages, and clean `wiki/` documentation.

<!-- sigmaos-whats-next:begin -->

## What's next

- **Declared maturity:** `Implemented`
- **Next milestone:** IPv6-aware probing and signed mirrorlist verification
- **Test evidence:** 42 tests green: 28 unit tests (including the 7 pre-existing tests unmodified), 9 mock-server integration tests, and 5 property tests run at 256 cases each; cargo fmt --check, cargo clippy --all-targets --all-features -- -D warnings, cargo build, and cargo test all pass locally and in CI
- Declared next milestone: IPv6-aware probing and signed mirrorlist verification
- Harden edge cases, extend differential tests against the reference behavior, and wire the component into the ISO image / dependent suites.
- Agent entry points: `AGENTS.md` (rules), `STATUS.md` (current state + fleet connections), `COMPONENT.toml` (contract), `wiki/` (full docs).

<!-- sigmaos-whats-next:end -->
