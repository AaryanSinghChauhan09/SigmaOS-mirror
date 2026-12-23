---
name: sigmaos-mirror-maintenance
description: Maintenance rules, current status, competitor gap analysis, and verification gates for SigmaOS-mirror.
---

# SigmaOS-mirror — Component Maintenance Skill

Use this skill whenever modifying `SigmaOS-mirror` code, tests, manifests, or documentation.

## 1. Component Identity

| Field | Value |
|-------|-------|
| **Name** | `SigmaOS-mirror` |
| **Kebab** | `mirror` |
| **Description** | Mirror speed tester and automatic selector for SigmaOS |
| **Version** | 0.2.0 |
| **Kind** | component |
| **Category** | package-management |
| **Language** | unknown |
| **License** | GPL-3.0-or-later |
| **Tier** | Not declared in COMPONENT.toml |
| **Provides** | None declared |
| **Depends on** | "SigmaOS-system" |

## 2. Current Status

- **Working State:** Implemented — see STATUS.md
- **Maturity:** implemented
- **Test Evidence:** 42 tests green (28 unit incl. the 7 pre-existing unmodified, 9 integration, 5 property tests at 256 cases); fmt/clippy/build/test gates pass
- **Next Milestone:** IPv6-aware probing and signed mirrorlist verification
- **CI Workflows:** arm-mirror-check.yml, arm-staging.yml, ci.yml
- **Git State:** `main` @ a0f7dee; uncommitted changes present

## 3. Rules & Guidelines

### 3.1 Non-Negotiable Directives (all SigmaOS repos)

- **SigmaOS Identity Only:** No upstream distro names, trademarks, or project references in shipped code, CLI output, comments, or UI strings. Internal skills and gap matrices may name competitors for benchmarking only.
- **No Demo, No Stub:** Every scaffold, `todo!()`, `unimplemented!()`, or dummy output must be real, tested, production-ready code before the work is considered done.
- **No Unsafe Code:** Rust crates enforce `#![forbid(unsafe_code)]` at the crate root. Exceptions only for kernel/driver/FFI crates with explicit, justified, reviewed `unsafe` blocks.
- **GPL-3.0-or-later:** All SigmaOS components carry `GPL-3.0-or-later`. Never introduce an incompatible license or strip license headers.
- **Zero Hardcoded Secrets:** No API keys, tokens, passwords, or private keys in source, configuration files, or logs. Use environment variables or `SigmaOS-secret-manager`.

### 3.2 Component-Specific Rules

### Package Manager-Specific Rules
- **Transaction Safety:** All install/remove/upgrade operations are atomic or rollback-safe.
- **Backend Isolation:** APT, pacman-compatible, and memory adapters isolated behind `PackageBackend`.
- **Argument Vectors:** Invoke system tools with argument vectors; never build shell commands from package names.
- **Validation:** Validate package selectors before process execution; insert `--` option terminator before user-controlled args.

### 3.3 Build & Test Commands

```sh
./tools-sigmaos.sh check
```

## 4. Competitor Gap Analysis

Compare this component against open-source operating system equivalents. Never surface competitor names in shipped code or UI — use them only in internal skills, gap matrices, and wiki benchmarks.

| Competitor OS | Equivalent Feature | SigmaOS Status | Gap | Action |
|---------------|-------------------|----------------|-----|--------|
| Open-source OS equivalent | Core functionality | See STATUS.md | No competitor gap analysis recorded | Complete gap analysis for this component |

## 5. Verification Gate (before any commit)

```sh
./tools-sigmaos.sh check
```

For `[contract]` (`provides` / `depends_on`) changes, also run:
```sh
make verify   # in sigmaos-work/SigmaOS/
```

## 6. Fleet Sync Requirements

- Keep `COMPONENT.toml` truthful: `description` must not be a placeholder, `provides` and `depends_on` must be accurate.
- Keep `AGENTS.md` current — must reference this skill and build/test commands.
- Keep `tools-sigmaos.sh` functional (`info`, `test`, `build`, `check`, `status` commands).
- Keep `wiki/` free of `$comp` placeholders; sync to GitHub Wiki (`SigmaOS.wiki.git`).
- Keep `STATUS.md` dated and accurate.
- Run `make verify` in `sigmaos-work/SigmaOS/` when `[contract]` fields change.

## 7. How to Apply This Skill

AI agents must load this skill before modifying `SigmaOS-mirror`:

```
Load: ~/.agents/skills/sigmaos-universal-component-maintenance/SKILL.md
Load: ~/.agents/skills/sigmaos-engineering-principles-extended/SKILL.md
Load: .agents/skills/sigmaos-mirror-maintenance/SKILL.md
Load: skills/sigmaos-mirror-maintenance/SKILL.md   (alternate path)
```

For domain-specific rules (Debian packaging, kernel development, desktop GUI, network protocols, security/auth, storage/filesystem), also load the matching domain skill from `~/.agents/skills/`.
