# Security and operating scope

## Supported scope

The v0.1 local application binds to IPv4 loopback, requires the expected
local Host/Origin, limits request and report sizes, validates workloads,
and admits one scan at a time. It can intentionally query arbitrary
permitted literal unicast endpoints from the operator's network.
The dashboard has no login because it is designed for local use.

Public hosting is outside this release. A hosted service would require
destination allowlisting and egress enforcement, authentication or other
admission controls, per-user limits, report isolation and operational
monitoring. Do not expose the existing arbitrary-destination local API
through a publicly accessible reverse proxy.

## Data handling

Rusif stores only the latest successful report in process memory. Exports
may contain queried domains, resolver endpoints, reply records, timestamps
and transport error strings. Experiment labels are operator-provided.
Review reports and screenshots before sharing. CSV formula-like text is
prefixed for safer import, but raw evidence should be treated as data.
Public DNS resolvers can observe sent queries and their available source
address.

## Reporting a security issue

Use the repository's private vulnerability reporting feature if it is
enabled. If unavailable, open a minimal issue requesting a private
contact method. Do not post exploitable details, credentials or private
measurement data in public issues. Include the affected version, a
minimal local reproduction and impact when using a private channel.
