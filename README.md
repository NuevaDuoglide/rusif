# Rusif

**DNS reliability, made simple.**

A Rust-powered, local-first DNS diagnostics toolkit for engineers, students,
and Internet infrastructure researchers. Compare DNS resolvers from your
device, investigate slow or failed responses, and export reproducible
measurement evidence.

[Quick start](#quick-start) · [Features](#features) · [Measurement evidence](#measurement-evidence) · [Architecture](#architecture) · [Documentation](#documentation)

![Rusif local scan configuration on desktop](docs/screenshots/01-configuration.png)

*Actual Rust-backed browser render using local test fixtures.*

## Features

- **Multi-resolver measurements** — compare up to four literal DNS endpoints, A/AAAA queries, and repeated attempts.
- **Bounded asynchronous transport** — connected UDP, DNS-over-TCP framing, automatic TCP fallback, per-attempt deadline, per-resolver pacing and a scan-level budget.
- **Reliability and latency analytics** — reply and address rates, RCODE distribution, failure classes, median, P95, dispersion, per-query summaries, and answer-set comparison.
- **Reproducible evidence** — canonical JSON and 30-column sample CSV from the same scan, including unsuccessful and incomplete jobs.
- **Local web dashboard** — embedded HTML, CSS and JavaScript; three-color interface, accessible controls and responsive results. No frontend build step.
- **Experiment runner** — controlled two-round measurements, checksums, and offline reconciliation of report data.

## Quick start

Rusif v0.1.0 targets local development on Linux and WSL with stable Rust
and Cargo, Git and a browser. Bash and Python are used for QA and experiments.
The first locked Cargo build needs access to dependencies.

```bash
cargo build --locked --release --target-dir target
./target/release/rusif serve --port 8080
```

Open **http://127.0.0.1:8080**. Select domains, resolver endpoints and
sampling settings, use **Validate plan** for the workload, and choose
**Run scan** to send DNS queries. The default configuration has 30 planned
logical attempts. Open Results to inspect metrics and download JSON or CSV.

Stop the local server with Ctrl+C. Choose another port with
`--port 8081` if 8080 is already occupied.

A dry run can also be performed from the CLI without DNS traffic:

```bash
./target/release/rusif plan --config examples/scan.json
```

### Loopback demo

Compare a full UDP reply against automatic TCP fallback without using
any public resolver. In two separate terminals, start the bundled fixtures:

```bash
python3 scripts/mock_dns_server.py --mode full --port 53535
```

```bash
python3 scripts/mock_dns_server.py --mode truncate --port 53536
```

On the dashboard deselect public presets, enable both custom resolvers,
enter `127.0.0.1:53535` and `127.0.0.1:53536`, choose `example.com`,
A and AAAA, 3 attempts, and Auto transport. The fixture scenario should
produce 12 completed address replies with six TCP fallbacks. Latency
values vary with the machine.

## Results dashboard

![Actual results dashboard showing Rust DNS fixture analytics](docs/screenshots/02-results-desktop.png)

[Mobile view](docs/screenshots/03-results-mobile.png) · [Timeout handling](docs/screenshots/04-timeout.png) · [Screenshot gallery](docs/screenshots/README.md)

## Measurement evidence

<!-- EXPERIMENT:BEGIN -->
Captured **2026-12-22 06:36 UTC** from network label **wifi**. Two rounds, 48 planned logical jobs; the profile uses A/AAAA for example.com and iana.org.

| Network | Resolver | Completed/planned | Valid replies | Reply % | Address % | Timeout % | P50 ms | P95 ms | Latency n |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|
| wifi | cloudflare | 24/24 | 24 | 100.00 | 100.00 | 0.00 | 21.53 | 25.69 | 24 |
| wifi | google | 24/24 | 24 | 100.00 | 100.00 | 0.00 | 21.26 | 93.76 | 24 |

[Full experiment summary](docs/evidence/public/summary.md) · [Raw reports, CSV and manifest](docs/evidence/README.md)
<!-- EXPERIMENT:END -->

**Interpretation:** observations apply to the recorded sessions and network
label. DNS caching, route changes, resolver policy and timing affect the
results. Differences do not establish interference or a general resolver
ranking. See the [experiment protocol](docs/experiment.md).

## Architecture

```mermaid
flowchart LR
    UI["Browser dashboard"] --> API["Axum local API"]
    CLI["CLI dry run"] --> PLAN["Configuration and plan"]
    API --> PLAN
    PLAN --> SCH["Tokio bounded scheduler"]
    SCH --> DNS["DNS codec and UDP/TCP transport"]
    DNS --> SCH
    SCH --> ANALYTICS["Metrics and consistency"]
    ANALYTICS --> REPORT["Canonical JSON and CSV"]
    REPORT --> API
    API --> UI
```

Rust is the measurement authority. The browser configures scans and
renders reports. The standalone Python experiment runner invokes the
same local API and aggregates verified exports.

| Component | Source |
|---|---|
| Input validation | [src/config.rs](src/config.rs) |
| DNS wire codec and transport | [src/dns/](src/dns/) |
| Scheduler and metrics | [src/engine/](src/engine/) |
| Analytics and exports | [src/report/](src/report/) |
| HTTP admission and retention | [src/api/](src/api/) |
| Dashboard | [web/](web/) |
| Integration tests | [tests/](tests/) |

## Local operating limits

| Setting | Limit |
|---|---:|
| Unique domains | 10 |
| Resolvers | 4 |
| Attempts per combination | 1–10 |
| Global concurrency | 1–8 |
| Per-attempt timeout | 100–5000 ms |
| Logical jobs per scan | 200 |
| Overall scan budget | 90 seconds |
| Concurrent scans | 1 |
| Retained report | Latest successful scan |
| Encoded JSON and CSV caps | 8 MiB each |

The API listens on IPv4 loopback. It intentionally supports custom
destinations for local diagnostics. It includes Host/Origin checks,
bounded inputs and report retention, but does not include the destination
policy, authentication, isolation and quotas required for a hosted
multi-user service. Read [SECURITY.md](SECURITY.md) before considering
deployment.

## Quality and reproducibility

The automated CI workflow runs the locked Rust build, formatting, strict
Clippy, all Rust tests, HTTP/API regressions, actual Chromium browser
tests, and a fresh two-round local DNS fixture experiment. It verifies
the committed public experiment **offline**; the CI tests only send DNS
queries to loopback fixtures.

```bash
rustup component add rustfmt clippy
python3 -m venv .venv
source .venv/bin/activate
python -m pip install -r requirements-qa.txt
python -m playwright install chromium
bash scripts/check_stage10.sh
```

Node.js is recommended for the independent JavaScript fixture checks.
System browser dependencies may be needed on Linux. See
[Contributing](CONTRIBUTING.md) for development and troubleshooting.

## Documentation

| Document | Purpose |
|---|---|
| [Architecture](docs/architecture.md) | Modules, data flow, API and boundaries |
| [Methodology](docs/methodology.md) | Rates, latency, consistency and interpretation |
| [Experiment protocol](docs/experiment.md) | Repeatable measurement and evidence layout |
| [Design system](docs/design-system.md) | Interface and accessibility |
| [QA guide](docs/STAGE8_QA.md) | Acceptance cases and failure recovery |
| [Release notes](docs/RELEASE_NOTES_v0.1.0.md) | Initial release scope |
| [Changelog](CHANGELOG.md) | Version history |
| [Contributing](CONTRIBUTING.md) | Development and checks |
| [Security](SECURITY.md) | Local boundary and responsible reporting |

## Roadmap

- v0.1 — local DNS measurement and reproducible evidence.
- v0.2 — saved experiment history and richer comparison workflows.
- v0.3 — encrypted DNS transport experiments (DoH/DoT).
- Later — authenticated hosted measurement with explicit egress policy and isolated workloads; optional distributed vantage points.

Rusif is an observability toolkit, not a recursive DNS server, DNSSEC
validator, bandwidth test, or automated censorship attribution system.

## License

[MIT](LICENSE).
