# RUSIF

**DNS reliability, made simple.**

Rusif is a local-first DNS diagnostics toolkit implemented primarily in Rust, designed for network engineers and Internet infrastructure researchers.

> **Current milestone: Stage 1 / readiness.** This version serves a local browser interface and validates DNS scan configurations. It does not transmit DNS packets or claim real measurements.

## Quick start

Prerequisites: stable Rust and Cargo, rustfmt, Clippy, Git, Bash and Python 3.
Node.js is optional for frontend logic testing; no npm installation or bundler is required.

```bash
cargo generate-lockfile
cargo fmt --all
bash scripts/check_stage1.sh
cargo run -- serve
```

Open **http://127.0.0.1:8080**. Choose domains, DNS resolvers and query types, then select **Validate plan**. The default example plans 30 logical attempts. Download a plan JSON file if needed.

Change the port:

```bash
cargo run -- serve --port 8081
```

Offline CLI validation:

```bash
cargo run -- plan --config examples/scan.json
```

The lockfile is intentionally not included because Rust was unavailable in the authoring environment. Generate and commit Cargo.lock locally before enabling CI.

## Stage 1 capabilities

- Axum HTTP server listening on IPv4 loopback only
- Embedded HTML/CSS/JS; no separate frontend build pipeline
- Exact authored palette: #FFFFFF, #00171F, #003459
- New scan, results empty state, about, responsive form
- Domain, resolver, QTYPE, timeout, concurrency and workload validation
- Local-only same-origin API with JSON body and workload limits
- 28 authored automated Rust tests
- Local HTTP smoke test, optional frontend logic and browser-fixture tests
- No scan results, DNS probes, or fabricated latency statistics

## Structure

```text
Browser form -> local Axum API -> Rust config validator -> ScanPlan (JSON)
                                      |
                                      +-> future DNS codec / transport / scheduler
                                          future analytics and reporting
```

## Documentation

- [Stage 1 operational guide](docs/STAGE1_READINESS.md)
- [Architecture](docs/architecture.md)
- [Design system](docs/design-system.md)
- [Measurement methodology](docs/methodology.md)
- [Authoring validation](docs/AUTHORING_VALIDATION.md)

## Roadmap

- Stage 1: local application readiness (source scaffold provided)
- Stage 2: DNS codec
- Stage 3: UDP/TCP transport
- Stage 4: bounded measurement scheduler
- Stage 5: live API integration
- Stage 6: results UI
- Stage 7: analytics and report export
- Stages 8–10: testing, actual experiment and documentation/release

Hosting and distributed measurements are explicitly deferred. A hosted server would measure DNS from the hosted network, not necessarily the visitor's local network. Never publicly expose arbitrary resolver endpoints.

## License

MIT (proposed for this project).
