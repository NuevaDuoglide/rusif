# Rusif experiment — wifi

- Profile: public
- UTC start: 2026-12-22T06:36:38.661456+00:00
- UTC finish: 2026-12-22T06:36:41.840460+00:00
- Git HEAD: c05ca0531020b52b684cf8c0bc31a35fd8e266e1
- Scope: Observed from the local computer and user-labelled network.
- Two rounds, opposite resolver order, 48 planned logical jobs.

| Network | Resolver | Completed/planned | Valid replies | Reply % | Address % | Timeout % | P50 ms | P95 ms | Latency n |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|
| wifi | cloudflare | 24/24 | 24 | 100.00 | 100.00 | 0.00 | 21.53 | 25.69 | 24 |
| wifi | google | 24/24 | 24 | 100.00 | 100.00 | 0.00 | 21.26 | 93.76 | 24 |

Rates use completed attempts. Latency uses only valid complete DNS replies; P50 and P95 are pooled from raw observations (nearest-rank P95), not averages of round percentiles. No reply gives N/A latency. Incomplete jobs remain in the denominators for completion coverage. Caching, route, protocol fallback and transient conditions can affect observations. These samples do not establish general resolver rankings, interference, or a causal network effect.
