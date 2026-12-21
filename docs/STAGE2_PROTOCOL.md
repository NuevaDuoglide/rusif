# RUSIF — Day 1 / Stage 2
## DNS Protocol Engineering

**Milestone:** build and verify DNS binary query and response handling in Rust.  
**Timebox:** 90 minutes after Stage 1 readiness.  
**Dependency:** existing Rusif Stage 1 repository and Cargo.lock.  
**Out of scope:** UDP/TCP sockets, live DNS queries, latency, actual DNSSEC verification, frontend result changes.

## 1. Objectives

Stage 2 turns the placeholder `src/dns/packet.rs` into an offline codec:

- build standard recursive A/AAAA queries (RD=1, QR=0, opcode QUERY, class IN);
- randomize 16-bit transaction IDs for normal jobs; deterministic IDs for fixtures;
- serialize DNS messages with Hickory Proto 0.25;
- validate response QR, opcode, transaction ID, question count, QNAME, QTYPE and QCLASS;
- inspect the TC flag without claiming incomplete answers are valid;
- decode complete responses, including compressed DNS names and negative RCODEs;
- extract answer owner, type, class, TTL and data;
- provide sorted unique observed address records of the requested type;
- categorise malformed, mismatched and truncated responses;
- demonstrate the codec offline and test independent wire fixtures.

## 2. Packet layout

DNS begins with a 12-byte header:

| Offset | Size | Field |
|---|---:|---|
| 0 | 2 | Transaction ID |
| 2 | 2 | Flags (QR, opcode, AA, TC, RD, RA and RCODE) |
| 4 | 2 | QDCOUNT |
| 6 | 2 | ANCOUNT |
| 8 | 2 | NSCOUNT |
| 10 | 2 | ARCOUNT |

A question contains QNAME labels, QTYPE and QCLASS. An answer RR contains owner name, record type, class, TTL, RDLENGTH and RDATA. Hickory handles name compression and wire encoding/decoding; Rusif owns validation policy and reporting. Transport framing is not part of the DNS message returned by this module.

### Query example

For example.com. A IN, transaction ID 0x1234 = 4660:

```text
12 34 01 00 00 01 00 00 00 00 00 00
07 65 78 61 6d 70 6c 65 03 63 6f 6d 00 00 01 00 01
```

29 bytes. ID is fixed only for reproducing fixtures. 0x0100 means RD is set, QR=0, opcode QUERY. No record is queried over the network.

## 3. Public Rust interface

| Function/type | Responsibility |
|---|---|
| build_query(domain, qtype) | Normalized query and randomized transaction ID |
| build_query_with_id(domain, qtype, id) | Reproducible fixture constructor |
| QueryPacket | Immutable expected ID, domain, type and raw wire bytes |
| validate_response(bytes, &query) | Match and decode a response, or return structured PacketError |
| ValidatedResponse::Complete | Complete matched DNS response (including negative RCODEs) |
| ValidatedResponse::Truncated | Matched TC=1 header and question; no answers consumed |
| AnswerRecord | Observed owner, type, class, TTL seconds, RDATA |
| PacketError | Specific validation or decoding failure |

Runtime flow:

```text
normalized domain + A/AAAA
        |
        v
build_query -> QueryPacket{id,domain,qtype,wire}
        |
        +-- transport later (Stage 3)
        |
response bytes -> length + header + question validation
        |
        +-- wrong identity/format -> PacketError
        +-- TC=1 -> Truncated -> future TCP fallback
        +-- TC=0 -> decode complete message -> CompleteResponse
```

No sockets exist in packet.rs. Stage 3 will use a connected UDP socket or validate the actual peer and will add TCP's two-byte message length prefix. It must enforce one deadline across each logical attempt and fallback.

## 4. Response semantics

- QR=1, QUERY opcode, exact ID and exactly one matching echoed question are required. QNAME comparison ignores DNS letter case; QTYPE and QCLASS must match.
- For TC=1, a complete matching header and question are mandatory; partial answer data is intentionally ignored. If the question is absent/malformed, reject the response rather than permitting fallback on unauthenticated identity.
- For TC=0, decode all declared sections. Extra trailing bytes are rejected.
- NOERROR, NXDOMAIN, SERVFAIL, REFUSED and other RCODEs can be syntactically valid matched responses. Negative RCODEs are observations, not necessarily application-level resolution success.
- NOERROR with an empty answer is not fabricated into an IP address.
- `observed_addresses` includes unique IN-class address records of the requested type in the answer section, not additional/glue records. It does not independently follow or validate a CNAME chain.
- Answer records preserve TTL and owner. Address sets omit TTL and ordering for future comparison.
- AD is a reported flag only, not DNSSEC validation or authentication of source. Transaction ID/question matching is necessary but not sufficient; transport peer checking is future work.
- The extended numeric RCODE remains available. Only common RCODE labels are mapped; other values remain RCODE_<number>. For truncated messages, only header low RCODE is provided.

## 5. Run an offline example

From the existing Rusif project root after applying the overlay:

```bash
cargo fmt --all
cargo check --locked --all-targets
cargo run --locked --example packet_codec -- --domain example.com --qtype A
```

The example prints JSON with network_io=false, normalized question, random ID, wire length and hex.

For a deterministic fixture:
```bash
cargo run --locked --example packet_codec -- \
  --domain example.com --qtype A --id 4660 \
  --response-hex tests/fixtures/a_response.hex
```

Expected fields (illustrative, not a runtime test result):
```json
{
  "stage": 2,
  "mode": "offline_packet_inspection",
  "network_io": false,
  "query": {
    "id": 4660,
    "domain": "example.com.",
    "qtype": "A",
    "wire_bytes": 29
  },
  "fixture_response": {
    "kind": "complete",
    "rcode": 0,
    "rcode_name": "NOERROR",
    "observed_addresses": ["192.0.2.10"]
  }
}
```

Additional fields include wire hex, detailed answer records, TTL and flags. The documentation IP is a fixture, not a real DNS result.

```bash
cargo run --locked --example packet_codec -- \
  --domain example.com --qtype AAAA --id 4660 \
  --response-hex tests/fixtures/aaaa_response.hex

cargo run --locked --example packet_codec -- \
  --domain example.com --qtype A --id 4660 \
  --response-hex tests/fixtures/nxdomain_response.hex

cargo run --locked --example packet_codec -- \
  --domain example.com --qtype A --id 4660 \
  --response-hex tests/fixtures/truncated_response.hex
```

Expected: AAAA 2001:db8::10, NXDOMAIN code 3 and empty address set, TC fixture kind=truncated. An ID mismatch example must exit nonzero:

```bash
cargo run --locked --example packet_codec -- \
  --domain example.com --qtype A --id 999 \
  --response-hex tests/fixtures/a_response.hex
echo $?
```

## 6. Test strategy

25 packet tests are authored in tests/packet_test.rs:

- 4 query construction/validation tests;
- complete A and AAAA fixtures and TTL checks;
- valid negative RCODEs, empty answer, case-insensitive QNAME;
- ID, QR, opcode, question count, QNAME, QTYPE and QCLASS mismatches;
- TC matching, TC bad identity, missing question, incomplete TC=0 response;
- message length, trailing bytes, duplicate records and additional/glue exclusion, RCODE names.

The four raw hex vectors are independently checked with Python:
```bash
python3 scripts/check_packet_fixtures.py
```

This is a check of the fixture bytes only, not the Rust codec. Actual tests:
```bash
cargo test --locked --test packet_test
cargo test --locked --all-targets
cargo clippy --locked --all-targets --all-features -- -D warnings
```

Stage 1 authored 28 tests and Stage 2 adds 25 (53 total if the original tests remain unchanged). No CI public DNS dependencies are introduced.

## 7. Readiness gate

```bash
bash scripts/check_stage2.sh
cat reports/stage2_readiness.txt
```

The script runs fixture checks, Stage 1 regression gate, focused DNS tests, four offline examples and JSON report assertions. It creates stage2_a.json, stage2_aaaa.json, stage2_nxdomain.json, and stage2_truncated.json under reports/. They are demonstration/fixture evidence; not real measurement reports. The reports directory stays ignored by Git.

Expected terminal gate output:
```text
Stage 2: READY (DNS codec only; no live transport)
```

Stage 1 UI and health API stay unchanged: still shows Stage 1 planning capability, no fake metrics, live scans disabled.

## 8. Stage 3 handoff

Stage 3 will introduce the Tokio UDP/TCP transport modules and a deterministic mock responder. It will use QueryPacket::wire() to send and validate_response() after receiving. TC is a distinct outcome; auto mode may retry TCP only after a matching truncated UDP reply. Add source/peer validation, timeout, TCP frame bounds and non-root local integration tests. No latency is measured in Stage 2.

## References

- RFC 1035: https://www.rfc-editor.org/rfc/rfc1035
- RFC 7766: https://www.rfc-editor.org/rfc/rfc7766
- Hickory Proto 0.25.2: https://docs.rs/crate/hickory-proto/0.25.2
- Hickory 0.25.2 Message, Query, Header and BinDecoder documentation (version-specific mirror): https://wide.gitlabpages.inria.fr/data-wallet-prototype/hickory_proto/

## Authoring verification

Rust toolchain was not available in the authoring environment. The source and tests are prepared using the inspected Hickory Proto 0.25.2 API, but compilation, Clippy, Rust tests and CLI runtime must be verified locally. The deterministic raw fixtures were independently checked. No network measurement or Rust success is claimed.
