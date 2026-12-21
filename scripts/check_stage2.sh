#!/usr/bin/env bash
# Stage 2 validates Stage 1 and the offline DNS codec.
set -uo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.." || exit 1
mkdir -p reports || exit 1
log="reports/stage2_readiness.txt"
: > "$log" || exit 1
pass=0
fail=0
blocked=0
say() { printf '%s\n' "$*" | tee -a "$log"; }
check() {
  local name="$1"; shift
  say "== $name =="
  if "$@" >>"$log" 2>&1; then
    pass=$((pass+1)); say "PASS: $name"
    return 0
  fi
  fail=$((fail+1)); say "FAIL: $name (see $log)"
  return 1
}
block() { blocked=$((blocked+1)); say "BLOCKED: $*"; }
structure() {
  local path
  for path in src/dns/packet.rs tests/packet_test.rs \
    tests/fixtures/{a_response,aaaa_response,nxdomain_response,truncated_response}.hex \
    examples/packet_codec.rs scripts/check_stage1.sh scripts/check_packet_fixtures.py \
    docs/STAGE2_PROTOCOL.md; do
    [[ -f "$path" ]] || { printf 'Missing: %s\n' "$path"; return 1; }
  done
}
run_fixture() {
  local qtype="$1" file="$2" out="$3"
  cargo run --locked --quiet --example packet_codec -- \
    --domain example.com --qtype "$qtype" --id 4660 \
    --response-hex "tests/fixtures/$file" > "reports/$out"
}
verify_report() {
  python3 - "$@" <<'PY'
import json, sys
from pathlib import Path
file, kind, expected_code, address = sys.argv[1:]
data = json.loads((Path("reports") / file).read_text())
assert data["stage"] == 2 and data["network_io"] is False
assert data["query"]["id"] == 4660
assert data["query"]["domain"] == "example.com."
reply = data["fixture_response"]
assert reply["kind"] == kind
if kind == "complete":
    assert reply["rcode"] == int(expected_code)
    assert reply["observed_addresses"] == ([address] if address else [])
else:
    assert reply["header_rcode"] == int(expected_code)
print("verified", file)
PY
}

say "Rusif Stage 2 readiness"
say "Timestamp UTC: $(date -u +'%Y-%m-%dT%H:%M:%SZ')"
say "Scope: DNS query/response codec and fixture tests only; no live DNS packets."
check "Stage 2 file structure" structure || true
if command -v python3 >/dev/null 2>&1; then
  check "Independent DNS wire fixture check" python3 scripts/check_packet_fixtures.py || true
else
  block "Python 3 required for fixture and report verification"
fi

if ! command -v rustc >/dev/null 2>&1 || ! command -v cargo >/dev/null 2>&1; then
  block "Rust compiler and Cargo required"
elif [[ ! -f Cargo.lock ]]; then
  block "Cargo.lock missing; finish Stage 1 first"
else
  check "Stage 1 regression gate (including all current tests)" bash scripts/check_stage1.sh || true
  check "Focused DNS packet tests" cargo test --locked --test packet_test || true
  check "Encode query example and decode A fixture" run_fixture a a_response.hex stage2_a.json \
    && check "A report contents" verify_report stage2_a.json complete 0 192.0.2.10 || true
  check "Decode AAAA fixture" run_fixture aaaa aaaa_response.hex stage2_aaaa.json \
    && check "AAAA report contents" verify_report stage2_aaaa.json complete 0 2001:db8::10 || true
  check "Decode NXDOMAIN fixture" run_fixture a nxdomain_response.hex stage2_nxdomain.json \
    && check "NXDOMAIN report contents" verify_report stage2_nxdomain.json complete 3 "" || true
  check "Detect truncated fixture" run_fixture a truncated_response.hex stage2_truncated.json \
    && check "Truncated report contents" verify_report stage2_truncated.json truncated 0 "" || true
fi

say "Summary: $pass PASS | $fail FAIL | $blocked BLOCKED"
if ((fail > 0 || blocked > 0)); then
  say "Stage 2: NOT READY"
  exit 1
fi
say "Stage 2: READY (DNS codec only; no live transport)"
