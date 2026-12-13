# Probe Algorithm

## Probe flow

1. Load the state file and collect every **enabled** mirror.
2. Acquire a semaphore permit (default parallelism 8) so at most that many
   probes run concurrently; total wall time scales with the slowest mirror
   rather than the sum of all timeouts.
3. Send `HEAD <mirror-url>/sigmaos.db` with the configured timeout
   (default 2000 ms, overridable with `--timeout`).
4. If the mirror answers `404` for the database file, retry `HEAD <mirror-url>/`
   before declaring the mirror unreachable.
5. Record the elapsed round-trip time as `latency_ms`; a timeout or any
   transport error records `latency_ms = None` (unreachable) and probing of
   the remaining mirrors continues unaffected.
6. When `--throughput` is passed, issue `GET` on the path that answered,
   consume the body, and record `bytes / elapsed_seconds / 1024` as
   `throughput_kbps` (KiB/s).
7. Persist every result through `set_probe_result`, stamping
   `last_probed` with an ISO-8601 UTC timestamp.

An `http://` mirror is still probed, but ranking keeps it in a lower tier than
an equally reachable `https://` mirror.

## Composite score

For the set of probed, enabled mirrors (size `N`):

```
latency_rank(m)    = position of m when mirrors are sorted by latency_ms ascending
throughput_rank(m) = position of m when mirrors are sorted by throughput_kbps descending

composite_score(m) = 30 * latency_rank(m) / N + 70 * throughput_rank(m) / N
```

The value is scaled to an integer during computation; **lower is better**.
Mirrors that have never been probed receive `u64::MAX`, which keeps them
unranked behind every reachable mirror. When no mirror reports throughput,
all throughput ranks collapse to the latency ordering, so the score degrades
gracefully to latency-only ranking.

### Worked example

Three probed mirrors:

| Mirror | latency_ms | throughput_kbps |
|---|---|---|
| `sig-de` | 18 | 12 400 |
| `sig-us` | 20 | 9 000 |
| `sig-uk` | 18 | 1 000 |

Latency ranks (ascending): `sig-de` = 0, `sig-uk` = 0 (tie), `sig-us` = 2.
Throughput ranks (descending): `sig-de` = 0, `sig-us` = 1, `sig-uk` = 2.

```
score(sig-de) = 30*0/3 + 70*0/3 = 0     → best
score(sig-us) = 30*2/3 + 70*1/3 ≈ 43
score(sig-uk) = 30*0/3 + 70*2/3 ≈ 46
```

`sig-de` wins outright; `sig-us` edges out `sig-uk` despite the slightly higher
latency because throughput carries 70% of the weight.

## Tie-break decision tree

1. Tier: reachable HTTPS mirrors rank ahead of reachable HTTP mirrors, which
   rank ahead of enabled-but-unprobed mirrors.
2. Composite score: ascending (lower is better).
3. Geography: if scores tie, the mirror whose `country` equals the home
   country derived from `$LANG` (or `/etc/locale.conf`) comes first.
4. Identity: remaining ties are broken alphabetically by mirror ID, which
   guarantees a deterministic ordering everywhere else.
