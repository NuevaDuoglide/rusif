# Stage 7 — Canonical analytics and sample CSV

## Boundary and compatibility

Rust remains the measurement and analysis authority. Stage 4 scheduler and
existing metrics/consistency modules are unchanged; Stage 7 derives additional
analytics from the same ScanRun. The canonical ScanReport moves into
src/report/json.rs. API JSON retains stage=5, schema_version=1, existing
run, resolver_summaries and comparisons, and adds csv_url and analytics
(analytics_version=1). The UI is Stage 7, not a new incompatible API.

## Definitions

Each planned job is assigned exactly one outcome category:

- NOERROR with observed addresses; NOERROR with no observed addresses.
- Nonzero RCODE (e.g. NXDOMAIN, SERVFAIL, REFUSED): valid complete DNS
  response, not an address response.
- Direct timeout, network error, invalid response, truncated, TCP fallback
  failed. Fallback timeout is a subset of failed fallback, not another
  disjoint outcome. TCP fallback count can overlap valid replies/failures.
- Not started, budget cancelled, engine error. These aren't DNS timeouts.
- Missing evidence (defensive internal category; not a finding about a
  resolver). In valid runtime output it should be zero.

planned = sum of disjoint outcome buckets. Completed transport attempts include
replies and transport failures. Reply rate = valid replies / completed * 100.
Address yield = NOERROR replies with observed addresses / completed * 100.
Timeout rate = (direct timeout + timeout-caused fallback failures) / completed
* 100. All three rates null when no completed attempts. RCODE histogram counts
only complete valid responses. No invented latency for failures or no replies.

Latency uses Stage 4 valid complete reply durations (includes negative replies
and, when applicable, UDP-to-TCP fallback). Stage 7 adds population standard
deviation sqrt(sum((x-mean)^2)/n) and range max-min to min, mean, P50 ordinary
median, nearest-rank P95, max, and sample size. Population dispersion describes
only this observed set, **not packet jitter** or an SLA estimate. Single reply
has zero dispersion; no reply has null latency. Overall/per-query values pool
observations across resolvers; they don't rank resolver performance.
Per-resolver and per-domain/QTYPE breakdowns are calculated from raw samples.

Consistency overview counts consistent, different and insufficient-data groups,
full-coverage groups, and resolver/group pairs with more than one signature.
Differences can be legitimate due to caching, policy, CDN or geography. A
consistent set is not necessarily a stable single IP; no claims of cause,
censorship, or DNSSEC validation follow from these data.

## Canonical CSV

GET /api/v1/scans/{id}/samples.csv returns UTF-8 CSV with CRLF records and a
fixed 30-column header. Each planned logical job contributes one row in plan
order, including partial jobs. No extra row for automatic fallback. All row
IDs link to the canonical JSON report. Unavailable numeric/time/transport/
response values are blank, not 0. elapsed_ms is logical attempt duration;
reply_latency_ms is populated only for valid complete replies. started and
finished offsets are monotonic milliseconds relative to the scan start.
observed_addresses is pipe-separated; full answer records and other
details remain in JSON. authentic_data_flag is the observed AD bit only.

The existing csv crate handles delimiters, quoting, newlines and escaping.
Formula-like untrusted text (leading = + - @ or control whitespace) is
prefixed with an apostrophe for safer spreadsheet import. The raw original
text remains in JSON. This is a mitigation, not a guarantee for every
spreadsheet application's import policy. Treat CSV as data.

The API builds JSON and CSV from the same report before atomically replacing
the last cached report. Both have independent encoded output limits of
8 MiB; combined retained bytes up to 16 MiB (not a cap on total process
memory). A too-large CSV returns 507 csv_too_large and preserves the previous
report. CSV download doesn't rerun any DNS query. Missing/old report IDs
return 404 report_not_found. The browser fetches the ID-specific CSV produced
by Rust, and refuses stale report CSV rather than exporting the wrong scan.
JSON download continues to work from the browser copy even if evicted.

## Validation

Eight report/analytics/CSV tests with explicit synthetic data and four API tests
with real loopback or no DNS. Old Stage 1–6 tests remain and Stage 6 mock
fieldset assertion is corrected to check the actual disabled domain input;
the artificial fixture delay is 1.5 seconds to make the running-state check
reliable. Stage 7 Node fixture tests the analytics DOM and CSV request.
Live gate uses actual Rust release HTTP with full, truncate, NXDOMAIN and
silent Python loopback resolvers; verifies every CSV row matches raw report,
then exercises analytics and CSV/JSON downloads via real browser and a stale
ID rejection. No public DNS in automation.

Security boundary from Stage 5 remains: local-only, one active scan, body
limit, JSON/CSV encoded caps, Origin/Host checks, three-color local frontend.
Public deployment needs authentication, destination policy and abuse
controls; this stage is not deployment.
