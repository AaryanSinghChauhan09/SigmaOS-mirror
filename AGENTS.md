# AGENTS.md — SigmaOS-mirror
## Build & Test
```sh
cargo build
cargo test
cargo clippy --all-targets --all-features -- -D warnings
cargo fmt --check
```
Integration tests use a loopback mock HTTP server only. Set `SIGMAOS_LOG` to
`error` to suppress log noise.
## Rules
- No unsafe code (`#![forbid(unsafe_code)]` at crate roots).
- No hardcoded secrets; no panics on user-supplied input.
- Atomic writes only for state (`0600`) and pacman output (`0644`).
- SigmaOS identity only in user-facing output.
- Keep `CHANGELOG.md`, `wiki/`, `README.md`, and `COMPONENT.toml` in sync.
- GPL-3.0-or-later; single rolling `main` branch, no release tags.

## Repository Skill

- Read `.agents/skills/sigmaos-mirror-maintenance/SKILL.md` before changing code, tests, manifests, or documentation.
- Also load `~/.agents/skills/sigmaos-universal-component-maintenance/SKILL.md` (universal rules for all SigmaOS repos).
- Also load `~/.agents/skills/sigmaos-engineering-principles-extended/SKILL.md` (domain-specific rules).
- Also load `.agents/skills/sigmaos-debian-mint-parity/SKILL.md`, `.agents/skills/sigmaos-testing-and-verification/SKILL.md`, and `.agents/skills/sigmaos-docs-wiki-and-security/SKILL.md`.
