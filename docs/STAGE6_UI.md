# Stage 6 — Interactive local DNS dashboard

## Scope

The web UI calls the existing Stage 5 HTTP API. No Rust dependency or API
contract is changed; the executable banner announces Stage 6. The API health
and report envelopes intentionally stay stage 5, the run is stage 4, and
plan validation stays a Stage 1 dry run. Never rewrite those identifiers to
6 just because the browser UI advances.

- New scan: default 3 domains, Cloudflare and Google, A, 5 attempts; optional
  two custom literal IP:port resolvers (up to 4 total) plus AAAA, timeout,
  concurrency and transport. Server remains the authoritative validator.
- Validate plan explicitly invokes POST /api/v1/plans (no DNS traffic).
  Run scan explicitly invokes POST /api/v1/scans. Page load performs GET
  health and latest only; selecting presets does not send DNS packets.
- Workload estimator deduplicates domain spellings and bounds workload.
  Local form inputs and scan actions are locked while a request is pending.
  Running timer shows elapsed browser time, not estimated completion percent.
- Browser POST timeout is at least 115 seconds; the Rust engine budget is
  still 90 seconds. A disconnect or browser timeout does not cancel an
  admitted API worker. Don't auto-retry; check health and load latest.
- A valid report is rendered, whether complete or partial. Previous
  report remains when a scan returns an error/malformed report. Busy
  response/health offers check connection and load latest; no queuing or
  automatic retry. When a cached report is gone, a browser copy can still be
  exported if it has not been replaced/reloaded.

## Results

- Headline counts planned, completed, valid DNS replies and incomplete jobs.
  Denominators remain explicit. Completed includes transport failures.
- One resolver row shows outcome counts, reply rate (valid replies divided
  by completed attempts), direct + fallback timeout counts, P50, P95 and
  TCP fallback count. The chart uses backend medians with sample size.
  If no complete reply, N/A and unfilled bar. No fabricated 0 ms latency.
- Consistency table shows status plus coverage; evidence disclosure displays
  RCODE and observed address signatures. Differences are observations,
  not independent DNSSEC validation or proof of interference.
- Raw samples include completed, engine error, budget_cancelled and
  not_started; filter by resolver and outcome. Duration is per attempt,
  not always reply latency. Long answer lists and errors are excerpted in
  the table; download the full, unchanged JSON data for all evidence
  (pretty-printed browser serialization rather than exact HTTP byte order).
- JSON download uses a browser Blob with report ID. No CSV button yet;
  Stage 7 adds CSV and final analytics.

## Interface and local security

Exact authored colors #ffffff, #00171f, #003459. System fonts, square
controls, explicit labels, semantic headings/tables, keyboard focus, skip
link, live status, horizontally contained tables for small screens.
DOM text uses textContent, no innerHTML or generated inline styles. Bar
charts use native progress with authored colors, rather than dynamic
style attributes (compatible with the existing CSP).
No frontend network dependencies, framework or asset pipeline. Backend is
still loopback only; security and deployment boundaries from Stage 5 apply.
Do not expose the local API publicly without separate destination policy,
abuse controls, user isolation and HTTPS.

## Testing

Node DOM/fetch regression validates no automatic scans, both custom
resolvers, workload/dry-run, running controls, report/filter, malformed
response, busy, offline and reconnection. Stage 1 regression still invokes
this script (optional Node if missing). Python Playwright mock UI test uses
only local mock HTTP data with fixture vantage label; it is not Rust runtime
evidence. Live browser test launches the real built release and two
loopback DNS fixtures with ephemeral ports and uses the actual UI to
validate, scan, compare, filter and download JSON. It exercises eight
queries (four per resolver, four real TCP fallbacks). No automated public
DNS query. Browser screenshots and evidence remain in reports/, ignored by
Git. Mock screenshot filenames explicitly say mock. Don't commit fixture
measurements as public Internet observations.

The Stage 6 gate requires Playwright/Chromium browser tests plus the Stage 5
regression and production Rust browser smoke. Missing browser/compiler
causes BLOCKED, not fake passing status. Stage 7 continues the analytical
report and export pipeline.
