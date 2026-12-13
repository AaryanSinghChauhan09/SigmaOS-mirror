# Probe Algorithm

How SigmaOS-mirror measures mirrors and turns measurements into an ordering.

## Probe flow

1. Select every mirror with `enabled = true`.
2. Probe up to 8 mirrors concurrently (`tokio::sync::Semaphore` cap,
   configurable through `ProbeConfig.parallelism`).
3. For each mirror, send `HEAD <url>/sigmaos.db` with the configured timeout
   (default 2000 ms, `probe --timeout <ms>`):
   - HTTP 404 → retry `HEAD <url>/` and use that response instead.
   - Any success → record the elapsed round-trip time as `latency_ms`.
   - Timeout or transport error → record the mirror as unreachable
     (`latency_ms = None`, stale throughput cleared) and continue with the
     remaining mirrors.
4. When `probe --throughput` is requested, every mirror that answered the
   HEAD performs a timed `GET` of the same path; throughput is
   `bytes / elapsed / 1024` expressed as KiB/s and recorded as
   `throughput_kbps`.
5. Each result is stamped with an ISO-8601 UTC `last_probed` timestamp and
   persisted to the state file.

`http://` mirrors are still probed and remain selectable, but ranking places
reachable HTTPS mirrors ahead of them at every score.

## Composite score

For the set of enabled mirrors that answered a probe:

- `latency_rank(m)` = number of probed mirrors with strictly lower latency
  (0-based; equal latencies share a rank).
- `throughput_rank(m)` = number of probed mirrors with strictly higher
  throughput (0-based; higher throughput means a lower rank).
- `N` = number of probed enabled mirrors.

```
score(m) = 30 * latency_rank(m) + 70 * throughput_rank(m)   # lower is better
```

The weights encode that download throughput matters roughly twice as much
as round-trip latency for package downloads. Two fallbacks keep the ranking
well-defined:

- A mirror that has never answered a probe scores `u64::MAX`, so unprobed
  mirrors sort last.
- When throughput data is missing for any probed mirror (probing without
  `--throughput`), ranking falls back to latency only and the score equals
  the latency in milliseconds, keeping scores comparable across the whole set.

## Worked example

Three enabled mirrors, all HTTPS, probed with `--throughput`:

| Mirror | latency_ms | throughput_kbps |
|---|---|---|
| alpha | 20 | 9 000 |
| beta  | 20 | 500 |
| gamma | 40 | 9 000 |

Ranks and scores:

- `latency_rank`: alpha 0, beta 0, gamma 2 (two mirrors are strictly faster).
- `throughput_rank`: alpha 0, beta 2 (two mirrors are faster), gamma 0.
- `score(alpha) = 30*0 + 70*0 = 0`
- `score(beta)  = 30*0 + 70*2 = 140`
- `score(gamma) = 30*2 + 70*0 = 60`

Ranked order: alpha, gamma, beta. The higher-throughput mirror wins the
latency tie between alpha and beta, and gamma's slower latency outweighs its
good throughput.

## Tie-break decision tree

Given the enabled mirrors, `ranked_with_geo(home_country)` orders them as:

1. Tier 1: mirrors that answered a probe and use HTTPS.
2. Tier 2: mirrors that answered a probe over plain HTTP.
3. Tier 3: enabled mirrors that have not been probed.

Within a tier, sort by:

1. Composite score, ascending (unprobed mirrors score `u64::MAX`).
2. Mirrors whose `country` equals the home country (derived from `$LANG`,
   fallback `/etc/locale.conf`, else `XX`) come first.
3. Mirror id, ascending, guaranteeing a deterministic total order.

`best` returns the first entry of that ranked list, so a reachable HTTPS
mirror always wins over a faster plain-HTTP one, and `no mirrors configured`
is printed when no enabled mirror exists.
