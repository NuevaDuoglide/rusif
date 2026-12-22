# Rusif v0.1.0 — Initial local release

Rusif provides a reproducible local DNS measurement workflow for network
engineering and Internet infrastructure investigation.

## Highlights

- Measure A and AAAA queries against up to four DNS resolvers using UDP,
  TCP, or automatic truncation-aware fallback.
- Bound attempts, concurrency and scan duration while retaining failure
  and incomplete-job evidence.
- Inspect resolver and per-domain analytics, reply and address yield,
  RCODE distribution, latency statistics and observed answer signatures.
- Download canonical JSON and aligned sample CSV.
- Run a two-round experiment and verify its data offline.
- Use the embedded responsive dashboard without a frontend build system.

## Evidence

- [Real local fixture screenshots](screenshots/README.md)
- [Captured public experiment](evidence/public/summary.md)
- [Measurement methodology](methodology.md)
- [Quality assurance](STAGE8_QA.md)

Install from source with a locked release build:

```bash
cargo build --locked --release --target-dir target
./target/release/rusif serve --port 8080
```

Open http://127.0.0.1:8080.

## Known limits

Local-first, IPv4-loopback HTTP, DNS A/AAAA, UDP/TCP, one active scan,
latest report in memory. No hosted multi-user mode, persistent experiment
history, DoH/DoT, distributed measurement or independent DNSSEC validation.
The bundled experiment is a small observed session; it does not establish
causality or generalized resolver rankings.
