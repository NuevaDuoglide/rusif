# RUSIF
## DNS Reliability & Internet Diagnostics
### Master blueprint — local-first release v0.1.0

Prepared: 21 December 2026
Status: Design and implementation plan; Stage 1 has not started.

## 1. Product direction

Rusif replaces the earlier NusaResolve project identity. It keeps the DNS observability mission but prioritizes an approachable local web interface rather than a CLI-only experience. Its initial release is a small, serious engineering utility that can later become a hosted web service without rewriting the measurement engine.

Target users: network engineers, NOC personnel, ISP technicians, students, and researchers investigating connectivity. The project relates directly to telecom engineering, DNS infrastructure, Internet governance, and measurement of rural versus urban access networks.

The initial release answers four questions:

1. Did the selected DNS resolvers return valid replies?
2. How long did the DNS queries take?
3. Did response codes or observed answer sets differ between resolvers?
4. Can the experiment be reproduced from an exported report?

Rusif is not a recursive resolver, a packet sniffer, a general speed test, an Internet censorship detector, or an independent DNSSEC validator.

### Product identification

- Name: Rusif
- Repository and executable: rusif
- Proposed tagline: DNS reliability, made simple.
- v0.1.0: local-first web utility
- Implementation timebox: two days, approximately 16 focused hours after prerequisites are available.
- Proposed license: MIT, subject to the owner's approval.

## 2. Design language

Exact authored color palette:

| Token | Value | Role |
|---|---|---|
| paper | #FFFFFF | Main canvas, panels and inverse text |
| ink | #00171F | Body text, header, borders and primary typography |
| blue | #003459 | Buttons, active navigation, charts and emphasis |

Use white text on dark navy/blue. Avoid dark text over blue; use direct labels and white inverse text for contrast. Do not introduce green/red/orange status colors, tinted gradients, shadows or decorative imagery. Antialiasing by the operating system is outside the authored palette.

Visual style: retro-modern network utility, understated and functional. Square or subtly rounded corners (0–4 px), 1 px borders, standard system sans-serif for UI and monospace for addresses, numbers and raw DNS responses. Use spacing, explicit text and patterns rather than decorative badges. Form controls must have labels, keyboard focus indicators, and usable error messages. Tables scroll horizontally on narrow viewports.

### Layout

- Dark top bar: RUSIF / New Scan / Results / About; local runtime status.
- Main white workspace; max width around 1200 px, padded.
- Desktop: two-column scan form (domains left, resolver selection and settings right), then full-width results. Narrow devices: single-column form and scrollable tables.
- Footer: version, measurement source, local-only notice.
- Advanced settings are collapsed by default.
- Do not render invented metrics when no scan has run.

### View A: New Scan

```text
RUSIF                  New Scan | Results | About         LOCAL
────────────────────────────────────────────────────────────────
DNS diagnostic scan
Domains                         Resolvers
┌───────────────────────────┐   [x] Cloudflare  1.1.1.1
│ example.com               │   [x] Google      8.8.8.8
│ ietf.org                  │   [ ] Custom resolver
│ itb.ac.id                 │
└───────────────────────────┘   Query type [x] A [x] AAAA
Advanced settings ▸             Attempts per combination [5]
Planned attempts: 60            [ RUN SCAN ]
────────────────────────────────────────────────────────────────
Source: this device                        Rusif v0.1.0
```

Default: one example domain or prefilled example list, Cloudflare + Google selected, A selected (AAAA opt-in), 5 attempts, 2-second attempt deadline, maximum 4 concurrent attempts, auto transport. Show planned attempt count before submission. The mock above is an example with 3 domains, 2 resolvers, 2 types and 5 attempts, i.e., 60 planned attempts.

### View B: Results

```text
RUSIF                   New Scan | Results | About        LOCAL
────────────────────────────────────────────────────────────────
Scan report                            [JSON] [CSV] [New scan]
Planned: 100     Completed: 100     Source: this device

REPLY RATE         MEDIAN LATENCY          TIMEOUTS
  98.0%                 24 ms                  2

Resolver       Attempts  Replies  P50 ms  P95 ms  Timeouts
Cloudflare           50       50      18      28         0
Google               50       48      30      49         2
────────────────────────────────────────────────────────────────
Observations
* Answer-set difference for example.com A [Details]
* Two timed-out attempts for Google
────────────────────────────────────────────────────────────────
Query details [Resolver ▾] [Domain ▾] [Status ▾]
Domain             Resolver       Type    RCODE      ms
example.com.       cloudflare     A       NOERROR    18.1
example.com.       google         A       NOERROR    29.6
```

All values are illustrative, not measured results. In real results, display planned, started, completed, and not-started counts independently when a scan is interrupted or exceeds its overall deadline. Show "N/A" for metrics with no valid samples. A valid NXDOMAIN or SERVFAIL reply contributes to reply-rate but not to successful resolution. A difference in answers alone does not prove interference.

### View C: About

Show purpose, measurement semantics, version, attribution/standards, local execution source, limitations, and export format. Avoid unnecessary pages or user accounts.

### Interaction states

- Idle: valid example defaults, Run Scan enabled only for valid form.
- Invalid: field-specific error, no request.
- Running: show status and elapsed time; disable duplicate submission. Honest indeterminate progress, not fake percentages.
- Complete: result table, observations and exports.
- Partial: show completed samples and unfinished counts; label as partial.
- Failed: useful error and retry affordance; distinguish invalid input from genuine DNS timeout outcomes.
- Empty result: N/A rather than zero latency.
- Reload: current report may be lost; download it to retain evidence. No persistent history in v0.1.

## 3. Requirements and scope

### Core must-have

| ID | Requirement |
|---|---|
| R01 | Local browser UI, simple defaults, advanced settings and input validation |
| R02 | Supported DNS query types A and AAAA |
| R03 | UDP query transport and explicit TCP mode; auto fallback for DNS replies with TC set |
| R04 | Multiple resolvers (two presets plus custom literal address in local mode) |
| R05 | Random transaction ID, validated matching response ID/question/type |
| R06 | Per-attempt deadline, bounded concurrency, overall scan budget |
| R07 | Mean, median (P50), nearest-rank P95, min/max, reply and timeout rates |
| R08 | Per-resolver and per-domain/QTYPE comparison; RCODE and normalized answer-set differences |
| R09 | Raw query table with filters; local JSON and CSV downloads |
| R10 | Unit tests and deterministic local mock UDP/TCP integration tests |
| R11 | Reproducible GitHub README, CI, release build and real measurement experiment |

### Scope cut line

If time becomes tight, remove optional visual latency charts, real-time progress, extra CLI commands, history, screenshots beyond essential evidence, and secondary sorting/filter polish before removing core correctness. End Day 2 with a working local UI, measured results, and honest tests rather than an unfinished large system.

Not in v0.1: DNS over HTTPS/TLS, independent DNSSEC validation, scheduled measurements, distributed agents, database, authentication, cloud hosting, geolocation, AI, React/Node bundler, or complex multi-page routing.

## 4. Technical architecture

```text
Browser (HTML + CSS + small vanilla JS)
              │ same-origin HTTP/JSON
              ▼
       Axum local server
       UI routes + /api/v1/*
              │
              ▼
   Shared Rust measurement library
   Config validator → scan scheduler
              │
              ▼
    DNS packet codec (Hickory Proto)
    Tokio UDP/TCP + deadline handling
              │
              ▼
    Configured DNS resolvers
              │
              ▼
   Samples → statistics → observations
              │
              ▼
      ScanReport → JSON/CSV export
```

Rust handles measurement, network transport, scheduling, statistics, validation, report generation, and HTTP API. HTML/CSS/JS handles form input, requests, rendering, and downloading exports. A web browser cannot be the UDP DNS measurement agent; the Rust process is the measurement vantage point.

Design choices:
- Axum + Tokio for local HTTP and asynchronous sockets.
- Hickory Proto for DNS binary encoding/decoding, not a full recursive resolver.
- Clap for executable command handling, Serde/serde_json for shared types, csv for exported samples, rand for transaction IDs, anyhow/thiserror for errors, tracing for optional diagnostics.
- Native HTML/CSS and minimal JavaScript (no JS build pipeline).
- One Cargo package with a reusable library and executable.
- Embed three static assets (HTML/CSS/JS) in binary or serve known static files from a fixed directory; embedding preferred so release works without an extra frontend bundle.
- Default bind 127.0.0.1:8080 only; configurable port. No public listener.
- Cargo.lock generated with Cargo and committed. Determine exact dependency versions after local toolchain setup.

Planned commands (not implemented yet):
```bash
cargo run -- serve
# Browser: http://127.0.0.1:8080
cargo run -- serve --port 8081
cargo run -- --help
cargo run -- --version
```

Optional after core web UI works: a CLI scan mode using the same engine/library and a doctor command. CLI should not duplicate the DNS implementation.

## 5. Backend contract

Keep an explicit versioned API and measurement functions independent of HTTP:

| Method / path | Purpose |
|---|---|
| GET / | Embedded web page |
| GET /assets/app.css | Styles |
| GET /assets/app.js | JS interaction |
| GET /api/v1/health | Version, mode and basic runtime status |
| POST /api/v1/scans | Validate request and execute a bounded scan; return report |
| GET /api/v1/scans/:id/report.json | Download last retained report |
| GET /api/v1/scans/:id/samples.csv | Download last retained sample CSV |

Synchronous POST for v0.1 avoids a background-job system; it returns once a bounded scan is complete or its overall budget expires. Keep only the last report in bounded in-memory state. One active scan at a time. Old report IDs may return 404 after a later result or restart. Use HTTP 400 invalid request, 409 busy runtime, and meaningful structured errors. DNS failures are individual sample outcomes, not HTTP 500s. No fabricated "success" if all attempts time out.

### Proposed input contract

Example request (illustrative):
```json
{
  "domains": ["example.com", "ietf.org"],
  "resolvers": [
    {"name": "cloudflare", "endpoint": "1.1.1.1:53"},
    {"name": "google", "endpoint": "8.8.8.8:53"}
  ],
  "qtypes": ["A", "AAAA"],
  "attempts": 5,
  "timeout_ms": 2000,
  "concurrency": 4,
  "transport": "auto"
}
```

Normalize domains into absolute ASCII names, ignore blanks and duplicates; allow punycode labels, reject URLs and invalid host labels. Resolver labels unique and endpoints literal IP socket addresses (bracketed IPv6 supported), explicit port. Server validation is authoritative. Limits proposed: at most 10 unique domains, 4 resolvers, 2 QTYPEs, 10 attempts per combination, 200 total planned attempts, 1–8 concurrency, 100–5000 ms per-attempt timeout, overall 90-second scan budget. Apply modest per-resolver pacing; record attempts never started due to budget as not_started, not timeouts. UI can define smaller reasonable defaults.

### Shared data model

- ScanConfig: raw parameters after JSON or CLI input.
- ScanPlan: normalized domains/resolvers/QTYPEs and job count.
- QueryJob: domain, resolver, QTYPE, attempt index.
- DnsSample: job identity, UTC timestamp, final transport, initial transport, elapsed milliseconds, status, RCODE (optional), normalized records, TCP fallback flag and error category if present.
- ResolverSummary: planned/current attempt counts, valid replies, timeout/failure counts, latency summary, RCODE distribution.
- Observation: domain, QTYPE, affected resolvers, category and explanatory detail; never claim causation from disagreement.
- ScanReport: schema version, run id, timestamps, vantage point label, configuration, counts, partial/complete status, summary, observations, raw samples.

Use the same canonical report for the UI, JSON and CSV. Flatten each raw sample into one CSV row. Keep report IDs opaque, and restrict max report size.

## 6. Measurement methodology

Job count = unique domains × unique resolvers × unique QTYPEs × attempts.

For an attempt, construct a DNS query with a randomized transaction ID and recursion desired. Validate response identity, matching question, and complete packet. UDP uses a connected socket or otherwise validates the responder; automatic TCP fallback happens if a correctly matched response has TC set. TCP uses the DNS two-octet length prefix. The UDP and TCP fallback exchanges share one total deadline. Count fallback as part of the logical attempt, not a second independent planned job. Explicit TCP and UDP-only modes are useful in diagnosis.

Use a monotonic clock for durations. Report only observed reply latency; timeout duration is separate. Record outcomes for every started attempt, including errors. Valid negative responses (NXDOMAIN, SERVFAIL, NOERROR with no data) are valid replies and must not be mislabeled as successful address answers.

Metrics:
- Reply rate = valid complete responses / completed attempts × 100%; if no completed samples, N/A.
- Timeout rate = timed-out completed attempts / completed attempts × 100%; fallback timeout/failure semantics documented separately.
- Median latency = ordinary median of complete valid response durations.
- P95 = nearest-rank percentile of complete valid responses; state sample size and avoid overinterpreting tiny samples.
- Answer comparison: group by domain and QTYPE, deduplicate/address-normalize and sort, ignore TTL and ordering for equality; compare successful observed answer sets and RCODEs. Legitimate geographic, cache and CDN variation may explain differences. Report missing/not comparable data distinctly.

This local utility observes DNS from the user's network with the specified resolvers; it does not measure the entire Internet or determine whether a resolver is authoritative. The list of experiments and configs must preserve context and reproducibility.

## 7. Proposed repository

```text
rusif/
├── Cargo.toml
├── Cargo.lock                     # generated during Stage 1
├── src/
│   ├── main.rs
│   ├── lib.rs
│   ├── cli.rs
│   ├── config.rs
│   ├── models.rs
│   ├── error.rs
│   ├── dns/
│   │   ├── mod.rs
│   │   ├── packet.rs
│   │   ├── udp.rs
│   │   └── tcp.rs
│   ├── engine/
│   │   ├── mod.rs
│   │   ├── scheduler.rs
│   │   ├── metrics.rs
│   │   └── consistency.rs
│   ├── api/
│   │   ├── mod.rs
│   │   ├── routes.rs
│   │   └── state.rs
│   └── report/
│       ├── mod.rs
│       ├── json.rs
│       └── csv.rs
├── web/
│   ├── index.html
│   ├── app.css
│   └── app.js
├── tests/
│   ├── config_test.rs
│   ├── packet_test.rs
│   ├── transport_test.rs
│   ├── metrics_test.rs
│   └── api_test.rs
├── examples/
│   └── domains.txt
├── docs/
│   ├── architecture.md
│   ├── design-system.md
│   ├── methodology.md
│   ├── experiment.md
│   └── screenshots/
├── scripts/
│   └── check_release.sh
├── .github/workflows/ci.yml
├── .gitignore
├── README.md
├── CHANGELOG.md
└── LICENSE
```

## 8. Two-day execution plan

Day 1 objective: real DNS measurement engine plus local API.

| Stage | Time | Work | Exit gate |
|---|---:|---|---|
| 1. Readiness | 1 h (09:00–10:00) | New rusif package; deps; repo; typed config and design tokens; Axum health endpoint and static shell | cargo check, basic tests, localhost health and skeleton work |
| 2. DNS codec | 1.5 h (10:00–11:30) | A/AAAA message construction, random ID, decode and validation | deterministic codec tests pass |
| 3. Transport | 2 h (11:30–12:30; 13:30–14:30) | connected UDP, TCP framing, TC fallback, deadlines | local mock resolver tests and genuine optional DNS probe |
| 4. Scheduler | 1.5 h (14:30–16:00) | bounded jobs, pacing, failure retention, overall deadline | multi-resolver plan yields typed sample collection |
| 5. API wiring | 2 h (16:00–18:00) | HTTP validation, one-run guard, shared engine, health, report response | browser or curl can run a real bounded scan |

Day 2 objective: complete interface, analytical reports and evidence.

| Stage | Time | Work | Exit gate |
|---|---:|---|---|
| 6. User interface | 2 h (09:00–11:00) | new-scan form, defaults, advanced, running/error/partial states, results table | user can scan without CLI or raw JSON |
| 7. Analytics & export | 1.5 h (11:00–12:30) | summary, response-code and answer differences, CSV/JSON, N/A handling | report metrics consistent with raw samples |
| 8. Quality assurance | 2 h (13:30–15:30) | tests, API validation, keyboard checks, responsiveness and failed paths | fmt, clippy, tests, release build |
| 9. Experiments | 1 h (15:30–16:30) | compare two networks or two resolvers; retain actual raw results | reproducible experiment note and evidence |
| 10. Release | 1.5 h (16:30–18:00) | docs, screenshots, CI, tag v0.1.0 | another engineer can follow README to run it |

Timeboxes assume dependency installation and Rust basics. If compile or network issues consume time, prioritize correct single scan and readable output. Do not fake screenshots/tests/measurements.

## 9. Acceptance tests

Planned approximately 18–25 meaningful tests, not a line-count target:

- Config: duplicate names, invalid domain/endpoint, excessive job count, invalid QTYPE/timeout, defaults.
- Packet: A/AAAA encoding, matching ID/question, malformed response, distinct RCODE.
- Transport: local deterministic UDP and TCP, TC fallback, deadline, invalid response, unreachable/failing mock.
- Metrics: even/odd median, P95, no samples, negative response code, answer order invariance, partial scan.
- API: health, invalid request 400, busy 409, result shape and exports.
- UI manual: valid form, invalid form, disabled running button, real results, partial/failure handling, download, mobile width and keyboard focus.

Release gates:
```bash
cargo fmt --all -- --check
cargo clippy --locked --all-targets --all-features -- -D warnings
cargo test --locked --all-targets
cargo build --locked --release
```

Integration test networking uses local loopback, a mock fixture and ephemeral ports; CI should not depend on public resolvers. Live experiments are strictly separate.

## 10. Local safety and future deployment

Local version:
- Listen only on loopback, no public bind by default.
- Same-origin UI and API; no permissive CORS. Require JSON for scan requests, enforce expected Host/Origin when supplied, cap body and workload, keep one active scan.
- Custom resolver addresses are allowed intentionally for local troubleshooting; validate literal endpoint, avoid unspecified/multicast/broadcast destinations.
- Use DOM textContent rather than inserting user-controlled HTML, and avoid eval.
- Avoid retention of domains or raw measurements by default; user downloads results.
- Clear warning that selected resolvers receive DNS queries.

Public version (future, no deployment now):
- The initial hosted view would measure from the hosted server, not end-user network. Show that vantage point explicitly; client-side measurements would require a local measurement agent, not simply a hosted web UI.
- Introduce server-side resolver allowlist and egress firewall. Do not expose arbitrary address/port scanning, loopback/private/link-local/internal/cloud-metadata destinations or user-controlled resolver endpoints publicly. Keep port policies restrictive.
- Authenticate or otherwise enforce per-user and global concurrency/rate limits; restrict quotas, request sizes and durations.
- Add queue and per-user report isolation, persistence/retention policy where justified, TLS/reverse proxy, operational logs, monitoring, privacy and abuse review.
- Run as non-root, bind appropriately only behind a reverse proxy, add container/deployment docs; verify host supports outbound UDP/TCP DNS.
- Reuse src/dns, src/engine, models and report modules; change mostly API/job state and operations rather than rewrite.

Version roadmap:
v0.1 local working tool → v0.2 saved experiments & UX polish → v0.3 DoH/DoT comparison & measurement profiles → v0.4 hardened container/private hosted pilot → v0.5 authenticated web service → v1.0 optional distributed measurement agents and Internet observatory.

## 11. Portfolio presentation

GitHub tagline: "A Rust-powered, local-first DNS diagnostics toolkit for measuring resolver reliability, latency, and response consistency."

Demonstration: open the local app, select two resolvers, run a real scan, inspect P50/P95 and RCODE observations, export CSV/JSON, then show deterministic tests and measured Wi-Fi/mobile results. For a personally meaningful experiment, compare the same test plan on an urban and rural Indonesian connection. Report source, sample size, conditions and limitations; do not overgeneralize.

README: overview, motivation, screenshots, quick start, architecture, usage, methodology, actual experiments, test commands, limitations, and roadmap.

## 12. Approval before Stage 1

This blueprint is the new canonical project direction. Earlier NusaResolve files are retained unchanged; don't reuse their identity without renaming and adapting the code.

Stage 1 will create the Rusif-specific starter kit—not a complete DNS scanner—with the folder hierarchy, Cargo manifest and lockfile generated locally, local HTTP server, health endpoint, three-color UI shell, shared request/response data contracts, validation, readiness tests, README, and CI scaffold. Packet transmission starts after readiness.

Design decisions made for this proposal: local browser UI over a native desktop GUI; web API + Rust engine separation; three-color retro-modern design; no persistent database or public hosting in first release; initial A/AAAA queries; one active scan and consequential workload limits. These are proposed tradeoffs for the two-day deadline, not claims of implementation or verified runtime behavior.

## 13. Technical references

- Axum server and routing API: https://docs.rs/axum/latest/axum/fn.serve.html
- Axum Router: https://docs.rs/axum/latest/axum/struct.Router.html
- RFC 1035 (DNS wire protocol): https://www.rfc-editor.org/rfc/rfc1035
- RFC 7766 (DNS transport over TCP): https://www.rfc-editor.org/rfc/rfc7766
