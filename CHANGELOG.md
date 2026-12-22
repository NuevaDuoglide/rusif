# Changelog

## [0.1.0] — Initial local release

### Added

- Local Rust CLI and embedded dashboard for planning and execution.
- DNS wire-format query construction and validated A/AAAA reply parsing.
- UDP and TCP transport, truncation-aware fallback and bounded deadlines.
- Multi-resolver scheduling, per-resolver pacing, partial-report preservation.
- Versioned HTTP API, single-scan admission and atomic in-memory retention.
- Resolver/domain analytics, answer-set comparison, canonical JSON and sample CSV.
- Dashboard with keyboard navigation, responsive layouts and explicit failure states.
- Automated Rust, HTTP, JavaScript and rendered-browser regressions.
- Two-round experiment capture with offline checksum and data reconciliation.
- Release documentation, verified experiment evidence and fixture screenshots.

### Scope

The initial release operates locally on IPv4 loopback and supports A/AAAA
measurements over UDP and TCP. Hosted multi-user deployment, encrypted
DNS, persistent history and distributed measurement are future work.
