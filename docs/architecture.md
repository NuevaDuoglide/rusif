# Architecture

Rusif v0.1.0 is a local Rust measurement process with an embedded web UI.
The browser is an HTTP client, not the DNS measurement agent.

## Runtime data flow

```mermaid
sequenceDiagram
    participant B as Browser or experiment runner
    participant A as Axum API
    participant P as Plan validator
    participant S as Tokio scheduler
    participant D as Selected DNS resolvers
    participant R as Report builder
    B->>A: POST /api/v1/plans
    A->>P: Build validated plan
    P-->>A: Validated plan
    A-->>B: Dry-run JSON
    B->>A: POST /api/v1/scans
    A->>P: Revalidate input
    A->>S: Acquire single-scan permit
    loop Bounded logical attempts
        S->>D: UDP or TCP DNS
        D-->>S: Reply or transport failure
    end
    S->>R: Complete or partial ScanRun
    R->>A: JSON + CSV, retain atomically
    A-->>B: Canonical report
    B->>A: GET ID-specific CSV
    A-->>B: Retained sample export
```

- `src/config.rs` normalizes domains, validates literal endpoints and
  enforces workload limits. CLI and HTTP use the same planner.
- `src/dns/` handles wire messages using Hickory Proto, transaction and
  question matching, UDP/TCP framing, and shared fallback deadlines.
- `src/engine/scheduler.rs` expands a reproducible Cartesian job plan,
  alternates resolvers, enforces global concurrency and one active query
  per resolver, and records completed, cancelled and unstarted jobs.
- `src/engine/metrics.rs` and `consistency.rs` derive initial summaries;
  `src/report/analytics.rs` adds outcome and query-group analytics.
- `src/report/json.rs` and `csv.rs` build bounded artifacts from one run.
- `src/api/` implements Axum routes and in-memory last-report retention.
- `web/` is embedded in the executable with `include_str!`.
- `scripts/run_stage9_experiment.py` orchestrates two independent API
  scans, exports raw results, and reconciles pooled observations.

## API contract

| Method | Path | Purpose |
|---|---|---|
| GET | `/` | Dashboard |
| GET | `/assets/app.css` | Styles |
| GET | `/assets/app.js` | Dashboard logic |
| GET | `/api/v1/health` | Status, admission and capability metadata |
| POST | `/api/v1/plans` | Validated dry-run plan, no DNS |
| POST | `/api/v1/scans` | Execute a bounded scan and retain report |
| GET | `/api/v1/scans/latest` | Latest retained canonical JSON |
| GET | `/api/v1/scans/{id}/report.json` | ID-specific JSON attachment |
| GET | `/api/v1/scans/{id}/samples.csv` | ID-specific sample CSV attachment |

The compatibility envelope retains `stage: 5` and `schema_version: 1`;
`run.stage` is 4 and `analytics.analytics_version` is 1. These are data
contract identifiers, not the release version. Health reports the actual
Cargo package version and `csv_enabled`.

Invalid config or malformed JSON returns 400; non-JSON request data 415;
body over 16 KiB 413; invalid Host/Origin 403; concurrent scans 409;
missing/evicted reports 404. The encoded JSON and CSV each have an
independent 8 MiB limit with 507 on overflow. A failed encoding does not
evict a previous retained report.

## Concurrency and lifecycle

One admitted scan owns its permit for the entire bounded worker task and
retention operation. A disconnected HTTP client does not release the
permit early. The engine retains every planned job, including budget
cancellation and jobs not started. Results are held in memory until a new
successful report replaces them or the process exits. Save exports before
starting another scan; a stale ID returns 404.

## Local boundaries

The backend binds to 127.0.0.1. Host and Origin validation, no-store,
CSP, no sniffing, bounded requests and admission control reduce local
exposure. Local DNS destination choice is deliberately available. The local
process can query private endpoints, so exposing it to arbitrary remote
users requires redesign. See [Security](../SECURITY.md).
