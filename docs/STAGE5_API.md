# Stage 5 — local HTTP scan API

## Architecture and routes

Rust/Axum owns request parsing, validation, admission, execution, and report
retention. Stage 4 remains independent of HTTP. No new Cargo dependency.
The browser remains a plan-validation UI until Stage 6; its stage, runtime
health check, and capability text are updated to avoid a false offline state.

| Method | Path | Behavior |
|---|---|---|
| GET | / | Embedded browser plan interface |
| GET | /assets/app.css and /assets/app.js | Embedded resources |
| GET | /api/v1/health | Stage 5, ready, measurement_enabled, scan_busy, bounds |
| POST | /api/v1/plans | Stage 1 normalized dry run, no DNS I/O |
| POST | /api/v1/scans | Validated synchronous scan and JSON report |
| GET | /api/v1/scans/latest | Last retained report (same JSON bytes) |
| GET | /api/v1/scans/{id}/report.json | Download last matching report |

The POST input is the existing ScanConfig contract (domains, resolvers, qtypes,
attempts, timeout_ms, concurrency, transport). The HTTP endpoint does not
accept an override of the 90-second overall scan budget. The limit is an
engine execution budget, not a hard bound on total HTTP time (which also
includes parsing, scheduling, serialization, and transferring response).

## State and guard

All Router clones share one AppState. Tokio Semaphore admits one scan
with try_acquire_owned; second valid POST while the slot is occupied is
rejected immediately with HTTP 409. Invalid requests are rejected before
admission. The bounded worker owns the permit through successful or failed
execution and retention; dropping the client call does not release the
permit early. A disconnected HTTP caller may still cause an already-admitted
scan to finish, so a later caller can retrieve its result through /latest.
One bounded worker is retained by the runtime, not an unbounded queue.
Server restart loses reports and stops running tasks. Graceful stop does
not guarantee a disconnected worker's report will survive.

Only the last successfully encoded report is retained in memory. It receives
a random opaque 128-bit id (32 hex characters); prior IDs return 404 after
replacement. Report bytes are shared immutably; downloads do not rerun scans.
This does not create a database or a history of report IDs. The report
serialization writer enforces an 8 MiB encoded byte cap; if exceeded, return
507 and keep the earlier report. This cap is not a total process-memory
bound (the scheduler retains decoded records before serialization).
No report body is written to disk unless the caller explicitly saves it.

## Response contract

Successful scan POST returns HTTP 200 with stage 5, schema_version 1,
report_id, report_url, run (Stage 4 ScanRun), resolver_summaries, comparisons.
run.plan is still the Stage 1 planning contract, dry_run true; the outer
report and run.samples are actual measurements. A report with only DNS timeouts
is still HTTP 200. A budget-limited run is partial and uses Stage 4 counts;
never confuse not_started / budget_cancelled with transport timeout.
Response JSON can be retrieved byte-for-byte with latest or the id route.

| Status | Meaning |
|---|---|
| 200 | A report was produced (complete or partial); not necessarily DNS success |
| 400 | Invalid JSON/schema or validated scan fields |
| 403 | Disallowed Host or Origin |
| 404 | Unknown route or missing/replaced report |
| 409 | One scan is already active |
| 413 | Request exceeds 16 KiB JSON limit |
| 415 | Missing/unsupported JSON media type |
| 500 | Internal engine or serialization failure |
| 507 | Encoded report exceeded retention cap |

Structured application errors use {"error":{"code":...,"message":...,"field":...}}.
Framework-level unmatched method or malformed path may use framework responses.

## Local security boundary

The CLI continues binding 127.0.0.1 only. Host and Origin checks and
no-store/CSP response headers are preserved. JSON body limited to 16 KiB.
Maximum config/scheduler limits from Stage 1/4 preserved, including 200 jobs,
one active attempt per resolver and a 50 ms pause. No CORS, external scripts,
or automatic network probes on page load.

This is a local development tool, not a public scanning service. Custom
literal unicast IP:port resolvers remain allowed for local diagnostics and
loopback fixtures. Before remote deployment, implement authentication,
per-user/global rate limits, vetted DNS destination policy (including IPv4/
IPv6 private and metadata ranges and rebind/redirect considerations), reverse
proxy and HTTPS policy, disconnect/timeout policy, and process memory controls.
Never merely rebind the current local service to 0.0.0.0.

## Regression migration

Stage 1 API tests originally asserted stage=1, measurement_enabled=false and
501 on POST scans. Those assertions intentionally evolve to stage=5,
measurement_enabled=true and structured validation rejection for invalid
scan requests. Existing plan, static asset, security, CLI and config tests
remain. The Stage 1 live HTTP smoke validates the new health contract and
proves invalid requests don't scan. UI mocks now advertise Stage 5 while
remaining dry-run-only fixtures. Stage 2–4 gate scripts are unchanged.

Stage 5 adds 13 integration tests and three state/encoding unit tests.
Automated scan tests target loopback sockets only. The production HTTP smoke
uses actual Rust release server and independent Python DNS fixtures; it
exercises fallback, NXDOMAIN, 409, timeout, retention and old-id eviction.
The in-process partial test uses an injected shorter budget, never a request
parameter in the production API. Stage 7 will add CSV and final analytics.
