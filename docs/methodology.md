# Measurement methodology

## Sampling and timing

A scan is a Cartesian product of normalized unique domains, selected
resolvers, unique query types and attempts per combination. A logical job
can involve UDP followed by TCP on a truncated UDP response; it still
counts as one attempt. The time reported for such a job includes fallback.
The scheduler allows one active attempt per resolver, a 50 ms pause between
attempts on that resolver, and up to the validated global concurrency.
The attempt deadline is shared by automatic fallback. Whole-scan budget
is 90 seconds; not-started and budget-cancelled samples remain in reports.

Monotonic durations describe DNS attempt time from the local Rust process.
The UTC run start identifies the measurement session.

## Metrics

| Metric | Definition |
|---|---|
| Completion coverage | Completed transport attempts / planned jobs |
| Valid reply rate | Valid complete DNS replies / completed attempts |
| Address yield | NOERROR replies with observed addresses / completed attempts |
| Timeout rate | Direct timeout and timeout-caused fallback failure / completed attempts |
| P50 | Ordinary median of valid reply durations |
| P95 | Nearest rank, ceil(0.95 × n), over valid reply durations |
| Dispersion | Population standard deviation and max−min range |

Valid negative RCODEs such as NXDOMAIN and SERVFAIL are complete DNS replies,
but not returned addresses. The AD flag is a received bit, not independent
DNSSEC validation. A transport timeout, malformed response or truncated
UDP result without successful TCP fallback is not counted as a valid reply.
Unstarted and budget-cancelled jobs are not DNS timeouts. A zero completed
denominator yields null rates. No valid replies yields null latency.

Each report contains an outcome breakdown, overall/per-resolver/per-query
analytics and the raw job evidence. `reply_latency_ms` in CSV is absent for
unavailable reply latency; `elapsed_ms` can retain actual duration on
transport failures. Do not substitute zero for missing values.

## Answer consistency

Per domain and query type, Rusif observes a set of complete reply signatures
for each resolver. NOERROR signatures use address sets with duplicates and
ordering removed; nonzero RCODE signatures use the RCODE. Comparison does
not include TTL, reply ordering or full record equality. Fewer than two
resolvers with valid replies yields insufficient data. Missing resolver
coverage is disclosed separately.

Different signatures can have ordinary explanations, including caches,
resolver policy, CDN steering and route changes. Consistency is an
observation, not a diagnosis of interference or a verdict on resolver quality.

## Repeated experiments

The [experiment protocol](experiment.md) uses two rounds, reverses resolver
order, and saves each raw report before the next scan. Experiment-level
percentiles are recomputed from pooled valid durations, not averaged
percentiles. These bounded, small, non-randomized sessions do not estimate
national Internet quality or establish a causal effect of network changes.

## Further reading

- RFC 1035 — Domain Names: Implementation and Specification: https://www.rfc-editor.org/rfc/rfc1035
- RFC 7766 — DNS Transport over TCP: https://www.rfc-editor.org/rfc/rfc7766

The references are protocol reading material; Rusif implements the limited
measurement features described here rather than claiming unrestricted RFC
compliance.
