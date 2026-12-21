# Architecture — Stage 1

## Runtime

- `rusif serve --port 8080` binds to 127.0.0.1, and Ctrl+C requests graceful shutdown.
- `rusif plan --config examples/scan.json` uses the same validation, without HTTP.
- HTML, CSS and JavaScript are embedded in the executable with include_str!; no Node.js runtime is needed.
- Axum routes and validation are separate from the future DNS engine.

## API contract

| Path | Method | Stage 1 behavior |
|---|---|---|
| / | GET | Local web interface |
| /assets/app.css | GET | Three-color styles |
| /assets/app.js | GET | Form and navigation logic |
| /api/v1/health | GET | Runtime stage and measurement_enabled=false |
| /api/v1/plans | POST | Parse and validate ScanConfig; returns ScanPlan |
| /api/v1/scans | POST | 501 measurement_not_available |
| Anything unknown | — | 404 |

Plan endpoint requires JSON. Invalid field: 400, malformed JSON: 400, absent JSON content type: 415, oversized payload: 413, disallowed Host/Origin: 403. Body limit 16 KiB. A valid plan contains stage=1, dry_run=true, normalized domains, literal resolver endpoints, chosen QTYPEs, numeric limits and planned attempt count. It contains no measurement samples.

## Boundaries

Domain validation and all workload limits are enforced in Rust, not only in the frontend. Domain list may have blanks and duplicate names; valid host labels are ASCII and converted to lower-case absolute names. The API accepts literal IPv4 and bracketed IPv6 with explicit ports. Duplicate labels/endpoints and non-unicast targets are rejected. Local private/loopback resolver endpoints are intentional for a local diagnostic utility.

Local Host/Origin checks and no permissive CORS are defense in depth; bind remains loopback only. Read user-controlled values as text, not HTML. Do not treat these Stage 1 controls as sufficient for public deployment. Future hosted mode must enforce explicit resolver allowlists, egress policy, rate limits and access controls.

## Later integration

The future scheduler consumes ScanPlan and emits DnsSample per started logical job. Stage 2 implements dns/packet.rs. Stage 3 implements udp.rs and tcp.rs. Stage 4 implements scheduler.rs. Stage 5 will replace the scans_disabled handler with bounded execution and report state. Preserve plan validation as a distinct reusable API.

The estimate in the UI is non-authoritative; the server recomputes the validated plan.
