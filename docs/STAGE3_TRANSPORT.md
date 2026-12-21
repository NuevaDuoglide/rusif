# RUSIF — Day 1 / Stage 3
## UDP/TCP Network Transport

**Milestone:** use the Stage 2 DNS wire codec for one actual DNS query attempt.  
**Timebox:** 2 hours.  
**Scope:** local UDP/TCP sockets, matching response validation, TCP fallback, deadline handling, typed evidence, and repeatable mock tests.  
**Not in scope:** concurrent scan scheduler, web scan integration, aggregate metrics, public deployment, DNSSEC validation or encrypted DNS.

## 1. Runtime architecture

```text
QueryPacket (Stage 2)   endpoint + mode + timeout
         |                         |
         +------------+------------+
                      v
              transport::execute
              shared absolute deadline
                      |
        +-------------+---------------+
        |                             |
   UDP / auto                    explicit TCP
 connected socket                TCP connection
        |                             |
 send wire, recv + validate       two-byte length + wire
        |                             |
  matched TC=1 and auto?              |
        | yes -> TCP same deadline ---+
        |
        v
 TransportAttempt: response / timeout / network_error /
 invalid_response / truncated / tcp_fallback_failed
```

The browser UI and /api/v1/scans endpoint remain in planning-only mode until Stage 5. Use the example transport_probe to exercise live measurement now.

## 2. Files and interface

| File | Responsibility |
|---|---|
| src/dns/udp.rs | Family-matched ephemeral bind, connected peer, send/receive, invalid datagram handling |
| src/dns/tcp.rs | Connect, two-octet length framing, exact reads, complete response validation |
| src/dns/transport.rs | Shared deadline and transport mode policy; typed single-attempt report |
| examples/transport_probe.rs | Single explicitly selected resolver and query; JSON output |
| tests/transport_test.rs | 23 deterministic loopback transport cases |
| scripts/mock_dns_server.py | Local-only Python fixture for manual inspection |
| scripts/check_transport_smoke.py | Actual Rust example vs loopback mock, JSON evidence |
| scripts/check_stage3.sh | Regression, focused tests and HTTP-free DNS transport smoke |

No new dependencies are required: existing Tokio, Hickory Proto, Rand, Serde, Clap and Thiserror suffice. Preserve the critical-section std linker fix from Stage 2.

### Module contract

```rust
use rusif::{
    dns::{packet::build_query, transport::execute},
    models::{QueryType, Transport},
};
use std::time::Duration;

let query = build_query("example.com", QueryType::A)?;
let endpoint = "127.0.0.1:53535".parse()?;
let result = execute(&query, endpoint, Transport::Auto, Duration::from_secs(2)).await?;
```

The code above is intended for an async context and requires a mock server on that port. Configuration failures return Err before socket creation. A started network attempt returns TransportAttempt, including failures. Stage 4 will turn this into a DnsSample with its QueryJob metadata and timestamp.

## 3. UDP policy

- Bind to the correct IP family on ephemeral source port (no root privilege needed).
- Connect UDP socket to the selected IP:port, so the OS filters unrelated peers.
- Send exactly one datagram containing DNS message bytes from QueryPacket.
- Receive with a sufficiently large buffer. Validate DNS ID, QR, opcode, question and length through Stage 2.
- If a response from the configured peer is invalid, ignore it and continue until a valid reply, deadline, I/O failure or limit of 16 discarded datagrams.
- If only invalid datagrams were received before the deadline, classify invalid_response, retaining the rejected count. A silent peer is timeout.
- There is no automatic retry on silence, RCODE failure, or invalid UDP reply.

## 4. TCP policy

DNS over TCP uses a two-octet big-endian length prefix (not part of the DNS payload). Connect to the explicit resolver endpoint, write the prefix + message, read the prefix exactly, reject length below 12, read the declared DNS payload exactly, then validate using Stage 2.

TCP may split across reads; read_exact handles that. An early EOF while reading prefix/body is invalid_response. A stalled read is timeout. One connection carries one query only in this release. No reuse, pipelining or TLS.

## 5. Mode and deadline behavior

| Mode | First transport | TC=1 | Timeout, bad reply, negative RCODE |
|---|---|---|---|
| udp | UDP | Report truncated | No fallback |
| tcp | TCP | Report truncated | No fallback |
| auto | UDP | Attempt TCP once | No fallback unless a matched TC=1 reply was received |

All bind/connect/write/read operations use the same absolute deadline. Tokio monotonic Instant includes UDP attempt and TCP fallback. A TCP failure following matched UDP truncation is tcp_fallback_failed, with nested failure.kind = timeout / network_error / invalid_response / truncated. A subsequent complete TCP reply is response with tcp_fallback=true.

The transport library accepts timeouts greater than zero and at most five seconds. The probe CLI uses 100–5000 ms. A future overall scan budget may use a shorter remaining deadline. elapsed_ms measures total client-side attempt duration, including socket setup and fallback. It is not resolver processing time, and failed attempt duration must never be aggregated as successful DNS reply latency.

## 6. Result contract

| Field | Meaning |
|---|---|
| resolver/domain/qtype/transaction_id | Query identity |
| requested_transport | auto/udp/tcp |
| initial_transport / final_transport | First and last attempted legs |
| timeout_ms | Configured logical attempt budget |
| elapsed_ms | Monotonic total elapsed time |
| outcome | Stage 1 QueryOutcome enum |
| tcp_fallback | Whether matched UDP TC triggered TCP leg |
| rejected_udp_datagrams | Invalid datagrams from designated UDP peer |
| response | Complete matched response metadata and records or null |
| truncated_response | Most recent matched TC header/question or null |
| failure | Typed terminal failure (kind, phase, message) or null |

A complete NXDOMAIN/SERVFAIL reply counts as outcome=response, not necessarily a successful address resolution. AD is just an observed flag. Source/ID/question matching is not cryptographic authentication. Do not treat differing records as evidence of interference without other evidence.

## 7. Local verification

Terminal A:
```bash
python3 scripts/mock_dns_server.py --mode truncate --port 53535
```

Terminal B (repository root):
```bash
cargo run --locked --example transport_probe -- \
  --domain example.com --qtype A --resolver 127.0.0.1:53535 \
  --mode auto --timeout-ms 2000
```

Expected fields: network_io=true, attempt.outcome=response, initial_transport=udp, final_transport=tcp, tcp_fallback=true, response.observed_addresses=["192.0.2.10"]. This is real loopback socket I/O but the mock address is constructed from a documentation network; it is NOT an Internet DNS measurement. Stop mock server with Ctrl+C.

Repeat using --mode udp: expected truncated with exit code 2; --mode tcp: expected complete response via TCP (no fallback). Restart mock with --mode full for a normal UDP reply and AAAA tests. --mode nxdomain tests negative replies; --mode silent tests timeouts.

### Optional real DNS probe

Execute only when you actually want to query a resolver using your local network, and use an authorized/public resolver:

```bash
cargo run --locked --example transport_probe -- \
  --domain example.com --qtype A --resolver 1.1.1.1:53 \
  --mode auto --timeout-ms 2000
```

Public DNS may be blocked, redirected, or unreachable on your network. Do not claim a predefined address or latency. This optional probe is not a readiness requirement. The selected resolver receives the domain you query. The Rust process is the measurement vantage point.

## 8. Quality gates

```bash
cargo fmt --all
cargo check --locked --all-targets
cargo test --locked --test transport_test
bash scripts/check_stage3.sh
cat reports/stage3_readiness.txt
```

The 23 tests cover UDP A/AAAA, negative replies, bad ID/question then valid, invalid-only, silent deadline, rejection cap, peer filtering, TC, TCP explicit, split frame, bad prefix, EOF, mismatch, silence, TC, fallback success/failure/TC, shared deadline and invalid inputs. Timed tests use local sockets rather than public resolver dependencies.

The readiness script includes the previous regression gate plus actual Rust probe smoke scenarios. Three fixture JSON outputs are written to reports/ with evidence_type=loopback_mock_dns_fixture. Their addresses and latency are not representative of an external network.

Expected gate: Stage 3: READY (single DNS attempt over UDP/TCP with auto fallback).

## 9. Handoff to Stage 4

Future scheduler:
1. Build a QueryPacket for every normalized QueryJob.
2. Call transport::execute with the remaining per-attempt/overall time budget.
3. Keep timeout, invalid and fallback-failed samples as explicit evidence.
4. Use bounded async concurrency and modest per-resolver pacing.
5. Map valid CompleteResponse to DnsSample; retain structured error and fallback context.
6. Mark unstarted jobs separately instead of fabricating timeouts.

The HTTP results interface remains disabled until scanner integration.

## References

- RFC 1035: https://www.rfc-editor.org/rfc/rfc1035
- RFC 7766: https://www.rfc-editor.org/rfc/rfc7766
- Tokio UdpSocket: https://docs.rs/tokio/latest/tokio/net/struct.UdpSocket.html
- Tokio timeout_at: https://docs.rs/tokio/latest/tokio/time/fn.timeout_at.html
