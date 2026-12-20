# SigmaOS-mirror

Mirror speed tester and automatic selector for SigmaOS. The component keeps.
responsiveness and keeps pacman pointed at the best available mirror. It
stores mirror metadata in `$XDG_STATE_HOME/sigmaos/mirror.json`, probes each
enabled mirror concurrently (latency, and optionally download throughput),
ranks candidates with a composite score that prefers HTTPS mirrors and the
user's home country, fetches published mirrorlists on demand, and writes the
ranked `/etc/pacman.d/sigmaos-mirrorlist` that the SigmaOS package tools
include.

## Quick start

```sh
cargo build
sigmaos-mirror fetch
sigmaos-mirror probe --throughput
sigmaos-mirror best
sigmaos-mirror apply
```

State persists under `$XDG_STATE_HOME/sigmaos/` (`~/.local/state/sigmaos/` by
default) and the pacman mirrorlist is written to
`/etc/pacman.d/sigmaos-mirrorlist`; see
[Architecture](Architecture.md) for the module map and file permissions.

## Pages

- [Architecture](Architecture.md) — module map, data flow, cross-component
  dependency diagram, permissions, and state-file schema.
- [Development](Development.md) — build and test instructions, contribution
  workflow, and the AI-agent rules for future development.
- [Probe-Algorithm](Probe-Algorithm.md) — probe flow, composite score formula,
  and tie-break decision tree with a worked example.
- [Mirrorlist-Format](Mirrorlist-Format.md) — mirrorlist line format, fetch
  protocol, and an example file.
- [Changelog](Changelog.md) — copy of the repository `CHANGELOG.md`.

## See Also

- [SigmaOS-repo](https://github.com/AaryanSinghChauhan09/SigmaOS-repo) — consumes the generated mirrorlist.
- [SigmaOS-update-system](https://github.com/AaryanSinghChauhan09/SigmaOS-update-system) — probes and applies mirrors before updating.
- [SigmaOS](https://github.com/AaryanSinghChauhan09/SigmaOS) — fleet connector and registry.
