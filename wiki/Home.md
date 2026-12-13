# SigmaOS-mirror

`SigmaOS-mirror` is the SigmaOS component that measures, ranks, and selects
the package mirrors a SigmaOS system downloads from. It stores mirror metadata
in a local state file, probes every enabled mirror concurrently for latency
(and optionally throughput), scores candidates with a composite
latency/throughput rank, breaks ties geographically using the system locale,
and writes a pacman-ready mirrorlist atomically.

## Quick start

```sh
sigmaos-mirror fetch
sigmaos-mirror probe --throughput
sigmaos-mirror apply
```

## Pages

- [Architecture](Architecture.md) — module map, cross-component diagram, file permissions, state schema.
- [Development](Development.md) — build/test instructions, contribution workflow, AI-agent rules.
- [Probe-Algorithm](Probe-Algorithm.md) — probe flow, composite score formula, tie-break decision tree.
- [Mirrorlist-Format](Mirrorlist-Format.md) — line format, comments, example file, default fetch URL.
- [Changelog](Changelog.md) — copy of the repository `CHANGELOG.md`.

See the repository [README](../README.md) for the full command reference and
`COMPONENT.toml` for the machine-readable component contract.
