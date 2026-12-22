# Stage 4 — bounded asynchronous scan engine

## Boundary

The scheduler accepts a raw Stage 1 ScanConfig, calls build_plan again, creates
one QueryJob per normalized domain × resolver × QTYPE × attempt, and reuses the
Stage 3 packet/transport engine without changing it. Public configuration
limits stay at 10 domains, 4 resolvers, 2 QTYPEs, 10 attempts per combination,
200 total logical jobs, 1–8 requested concurrency, and 100–5000 ms per attempt.
The default overall deadline is 90 seconds. A caller may shorten it, not extend
it. One matched truncated UDP reply may trigger TCP in the same logical job.
There are no automatic retries on silence.

## Scheduling decisions

- Round-robin resolver admission; job sequence is deterministic by attempt,
  domain, QTYPE then resolver. Results retain this order.
- One in-flight attempt per resolver, deliberately serial for that destination.
  Effective concurrency = min(requested concurrency, number of resolvers).
  The configured maximum remains 8; only 4 resolvers are accepted currently.
- Each resolver has a 50 ms cooldown after its last result is collected.
  Other eligible resolvers can run during this cooldown.
- Tokio JoinSet owns workers; dropping the scan future drops the JoinSet and
  aborts workers. Per-worker overall deadline cancels unfinished transport; the
  scheduler drains joins. Timing is not a hard real-time guarantee.
- No new jobs admitted past deadline. A worker admitted before budget but
  first polled after it is classified not_started. Overall budget wins if
  overall and per-attempt deadlines become ready together.
- No default outbound scan, no web endpoint enabled. Automated tests use only
  127.0.0.1.

## Outcome accounting

Every planned job contributes exactly one sample:
- completed: Stage 3 returned a transport outcome (including failures).
- budget_cancelled: worker started but was cancelled by overall deadline.
- not_started: no attempt started before overall budget.
- engine_error: internal packet construction/transport-config/task failure;
  no fabricated transport measurement. Exceptional JoinError start offset
  uses admission time because actual time is unavailable.

planned = completed + budget_cancelled + not_started + engine_errors.
started = completed + budget_cancelled + engine_errors.

Scan status is complete if all jobs returned a transport outcome, even when
there are zero valid replies. Partial includes internal errors and budget
exhaustion. Exit 0 = complete; 2 = partial; bad config returns nonzero
without a measurement report. The plan in run.plan is the Stage 1 dry-run
planning object, not a claim that Stage 4 skipped network IO. Actual
budget is run.budget_ms (plan.overall_budget_ms is the production cap).

Each completed sample includes original Stage 3 TransportAttempt: identity,
elapsed time, requested and actual transport, fallback, RCODE and decoded
response, nested failure. Monotonic offsets are relative to scan start; UTC
start uses Unix milliseconds. ScheduledSample retains the evidence rather
than flattening or editing Stage 1's unused future DnsSample contract.

## Preliminary metrics

Reply rate = valid complete replies / completed attempts; timeout rate =
(direct timeouts + fallback timeouts) / completed attempts. Fallback timeouts
are a subset of fallback failures. Both rates are null when there are no
completed attempts. Negative RCODE is still a structurally valid reply;
address reply requires NOERROR and observed requested-type addresses.
This is not independent DNSSEC validation or verified CNAME resolution.

Latency uses only complete valid DNS replies, including negative replies,
with total logical-attempt duration (including fallback). Queue and pacing
time excluded. Mean, min/max, ordinary median, nearest-rank P95 and sample
size. Small-sample P95 is not a robust SLA estimator.

Comparison is grouped by domain and QTYPE. Each resolver's set of unique
observed signatures consists of numeric RCODE and sorted unique observed
addresses for NOERROR; negative RCODE is compared by code only. TTL and
answer order are ignored. At least two resolvers with complete replies are
needed. Equal signature sets are consistent even if both varied within the
scan; differences not proof of a fault. A full_resolver_coverage flag means
at least one valid reply from each resolver; not every attempt succeeded.
Cache, policy, CDN or geography may legitimately cause differences. Stage 7
develops final analytics and export schema; no UI changes in this overlay.

## Interface for Stage 5

~~~rust
let run = rusif::engine::scheduler::run_scan(&config).await?;
let summaries = rusif::engine::metrics::summarize(&run);
let comparisons = rusif::engine::consistency::compare(&run);
~~~

Stage 5 must add HTTP validation, a single-run guard, local binding, and
bounded report response. Public deployment needs separate abuse controls
and target policy. This overlay does not expose an HTTP scan endpoint.

## Validation

Run cargo fmt --all, then bash scripts/check_stage4.sh. Full pass requires
a working Rust toolchain and Cargo.lock. The gate checks Stage 3 regression,
focused Rust tests and actual Rust scan example with Python loopback fixtures.
Do not publish fixture addresses as measured Internet performance.
