# Stage 9 — Reproducible DNS experiments

## Research question

How do the two selected DNS resolvers respond from the same local Rust
process during a bounded measurement session? Optionally repeat on a
second network to compare observations under similar configuration.

The v0.1 experiment runner is a Python standard-library orchestration
script. Actual DNS transport, validation, scheduling, per-round analytics,
JSON and sample CSV are produced by the existing Rust release backend.
Python saves those artifacts and pools raw observed latencies across the
two rounds for an experiment-level summary.

## Protocol

| Parameter | Value |
|---|---|
| Domains | example.com, iana.org |
| Query types | A, AAAA |
| Resolver count | 2 |
| Attempts per combination | 3 |
| Timeout per logical attempt | 2000 ms |
| Concurrency | 2 (one active attempt per resolver) |
| Transport | Auto (UDP to TCP on truncation) |
| Rounds | 2, reversed resolver order on round 2 |
| Planned logical jobs | 24/round; 48 total |
| Gap between rounds | 1 second |

The loopback profile starts two deterministic local fixtures: full reply
and UDP truncation with TCP fallback. Each round should yield 24 completed
valid address replies, 12 TCP fallbacks. The public profile uses the two
existing Rusif dashboard presets (Cloudflare 1.1.1.1:53 and Google 8.8.8.8:53)
and requires the explicit --allow-public-dns flag. DNS queries go to the
selected destinations only; the HTTP backend listens locally. Public
results are observed outcomes, with no expected positive performance
threshold. DNS may be blocked or unavailable on some networks; failed
attempts remain recorded.

The two rounds reduce a fixed ordering effect but are not independent
randomized trials. Caches are not flushed. Domain lists, query types and
attempts stay constant. Wait until a round has returned and both exports
are saved before starting the next.

Use neutral network labels, e.g. wifi and hotspot. The script records UTC
times, release binary SHA-256, Git HEAD, health metadata, configuration,
validated plan, raw report and CSV, and checksums. It does not discover
or log the computer's public IP, SSID or exact location. The network
label is supplied by the operator; it is not independently detected.
Binary hashes document the binary used, not a verified clean build
provenance claim. The public resolver sees the DNS queries sent and the
source address available to it. Use a network where this measurement is
permitted. Keep experiment captures private until reviewed.

## Evidence layout

All examples use ignored reports/ directories. Output must not already
exist. An interrupted capture keeps a running manifest and any saved
round files. Start a fresh output directory for a retry.

    reports/stage9/wifi/
      manifest.json
      health.json
      server.log
      round_01/
        config.json
        plan.json
        report.json
        samples.csv
      round_02/
        config.json
        plan.json
        report.json
        samples.csv
      summary.csv
      summary.md

The manifest is marked complete only after capture and final
reconciliation; a verification failure is marked verification_failed.
Verification reads the retained evidence locally. It checks SHA-256,
plan/config, expected ordered Cartesian jobs, report IDs, CSV mapping,
counts, Rust per-round analytics and recomputed summary bytes. Checksums
detect accidental changes, not deliberate tampering with all files.

## Interpretation

- Completion coverage = completed/planned. An incomplete job is not a
  DNS timeout.
- Reply rate = valid complete replies/completed. A valid NXDOMAIN or
  SERVFAIL contributes to the valid-reply denominator and numerator.
- Address yield = NOERROR with observed addresses/completed.
- Timeout rate = direct timeout + timeout-caused failed fallback, divided
  by completed attempts.
- P50 uses ordinary median; P95 uses nearest-rank ceil(0.95*n).
  The pooled summary combines valid reply durations from both rounds.
  It never averages two P95 values or substitutes zero for missing latency.
- A fallback measures the full logical attempt duration, including
  the fallback when applicable. Negative DNS replies can have latency.
- If no attempt completed, rates are N/A. If none returned valid DNS
  replies, latency and percentiles are N/A. Failure evidence is meaningful
  for the observed session, but insufficient for comparing latency.
- Examine round-level JSON for response code distributions, consistency
  observations, and differences by domain/query type before writing a
  conclusion. Raw CSV preserves failure types and incomplete jobs.

Small samples, temporal variation, cache state, anycast routing, resolver
policy, and local congestion confound causal comparisons. Do not infer
censorship, general resolver superiority, or national network quality from
this experiment. A numerical difference between Wi-Fi and a hotspot is
an observation from those labelled sessions, not proof of a network cause.

## Readiness

The Stage 9 gate runs pure synthetic calculation checks, verifies the
operator's saved public capture offline, runs full Stage 8 regression and
captures/reconciles a real loopback control experiment on fresh ports.
Five outer checks must pass. The public experiment is a separately invoked
operator action; the gate does not issue public DNS queries.

A public capture may have timeouts, network errors, incomplete jobs, or
zero valid responses and still be truthful evidence. Explain the coverage
and missing latency in your experiment note. A missing or corrupt capture
does not satisfy the gate. The loopback control must meet its deterministic
counts.

Stage 10 will integrate the verified evidence into release documentation
and the repository. No fabricated measurement or screenshot belongs in
the portfolio.
