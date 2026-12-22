# Stage 8 — Local quality assurance

Stage 8 completes the quality gate for Rusif v0.1.0 development. Stage 7
already covers the DNS engine, analytics, partial scans and actual browser
exports. Stage 8 adds real HTTP boundary testing and keyboard-driven
dashboard workflows. The production application, API contract, dependencies,
color palette and version stay unchanged.

## Gate

Run `bash scripts/check_stage8.sh` from the existing repository with the
Stage 6/7 Playwright environment active. The gate has five required checks.

| Check | Coverage |
|---|---|
| QA file structure | Existing Stage 7 and new Stage 8 scripts |
| Shell/Python syntax | QA harness parses |
| Full Stage 7 regression | Stage 1–7 including rustfmt, strict Clippy, all Rust targets, release build and browser regressions |
| Real HTTP QA | Production release binary, actual local DNS fixtures |
| Real browser QA | Keyboard navigation, plan/run/download controls, error recovery and layout |

The previous gate may report optional Node.js skips on systems without Node.
Browser QA remains required. Stage 8 emits READY only if all five outer
checks pass. Any failure or blocked prerequisite results in NOT READY.

## HTTP acceptance cases

The harness starts an isolated release server on a free loopback port.
It tests fresh health, byte-exact embedded HTML/CSS/JS, successful-response
cache and content headers, missing reports/routes (404), and method mismatch
(405).

It validates canonical domain/query-type deduplication and the 200-attempt
boundary, then checks invalid inputs on both plan and scan routes. Examples
include missing domains, malformed hostnames, duplicate resolvers, port
zero, zero attempts, excessive timeout/concurrency, and a 400-job plan.
Additional cases cover malformed JSON (400), invalid content type (415),
oversized request (413), foreign Host or Origin (403), and no retained report
after rejected requests. A passive loopback UDP socket checks that validation
and rejected requests send no queries to that configured endpoint.

A real silent fixture then runs four sequential attempts while another
request receives HTTP 409. The previous report remains available during
the running scan. The timeout report has four completed attempts, zero
valid replies, 100% timeout rate, null reply latency and blank CSV reply
latency cells. A subsequent successful scan proves the admission guard
releases and old report IDs expire.

## Browser acceptance cases

- Tab reaches the skip link; Enter moves focus to main content.
- Keyboard navigation reaches About and New Scan.
- Advanced settings can open via keyboard.
- Invalid domain validation shows an error, then valid input produces a
  downloaded dry-run plan. Validation never invokes the scan API.
- Explicit keyboard submission runs an actual silent fixture; zero valid
  replies, N/A latency, 100% timeout, focus on Results and byte-identical
  CSV download are checked.
- A subsequent full + silent scan shows one valid reply and 50% timeouts.
  Raw outcome filtering works and exactly two intentional scan requests
  are observed.
- At 1440, 768 and 390 CSS pixels, all three views have no document-level
  horizontal overflow. The raw sample table remains keyboard reachable
  and horizontally scrollable through its own container.
- Simulated health-request failure shows an offline state. Keyboard
  reconnect restores the live server and its retained report. Uncaught
  page JavaScript errors fail the test.

This is a targeted automated accessibility and layout check. It does not
claim a full WCAG audit, compatibility across all browsers, or accessibility
with every assistive technology.

## Evidence and limitations

Generated under ignored `reports/` by running the actual gate:

- `stage8_readiness.txt` — consolidated gate.
- `stage8_http_evidence.json` — real HTTP status and DNS observations.
- `stage8_browser_evidence.json` — actual browser checks and report ID.
- `stage8_configuration.png`, `stage8_timeout.png`, and
  `stage8_results_{1440,768,390}.png` — real rendered fixture screenshots.
- `stage8_server.log` — process startup/output for troubleshooting.

The gate clears previous Stage 8 evidence before execution. Each suite
writes its PASS JSON only after its own checks finish. A screenshot
generated before a failed assertion does not establish PASS. Evidence
is from deterministic local fixtures, not public DNS performance.

The SHA in each JSON identifies HEAD at the time of test execution;
uncommitted changes may also have been present. Re-run the final release
gate after the release documentation changes in Stage 10.

## Manual spot check

After the gate passes, optionally open the local dashboard and use Tab and
Shift+Tab, activate the navigation, expand Advanced settings, and inspect
the results at phone width in DevTools. Check that focus remains visible
on interactive controls and scrolling a wide table does not move the whole
page sideways. No measurements on public resolvers are required for QA.

Stage 9 is the reproducible DNS experiment. Stage 10 will finalize
portfolio/release documentation, CI, screenshots and the v0.1.0 tag.
