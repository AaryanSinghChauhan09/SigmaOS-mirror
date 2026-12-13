# Mirrorlist Format

## Line format

A mirrorlist is a UTF-8 text document. Each data line contains exactly three
whitespace-separated fields:

```
<id> <url> <country>
```

- `<id>` — stable mirror identifier used as the state-file key.
- `<url>` — mirror root; must start with `http://` or `https://`.
- `<country>` — ISO 3166-1 alpha-2 territory code (`XX` when unknown).

## Comment syntax

Lines that are empty or begin with `#` are ignored. Malformed data lines
(wrong field count or an unsupported URL scheme) are reported as warnings and
skipped; parsing continues with the rest of the file.

## Example file

```
# SigmaOS mirrors
sig-de https://de.mirror.sigmaos.dev/ DE
sig-us https://us.mirror.sigmaos.dev/ US
sig-uk https://uk.mirror.sigmaos.dev/ UK
```

## Default fetch URL

`sigmaos-mirror fetch` downloads from
`https://repo.sigmaos.dev/mirrorlist` unless `--url <URL>` overrides it.
Fetched mirrors are merged into the state file: existing entries keep their
`enabled` flag and any recorded latency/throughput data, and only their `url`
and `country` fields are refreshed.
