#!/usr/bin/env bash
set -uo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.." || exit 1
mkdir -p reports || exit 1
log="reports/stage3_readiness.txt"
: > "$log" || exit 1
pass=0; fail=0; blocked=0
say() { printf '%s\n' "$*" | tee -a "$log"; }
check() {
  local name="$1"; shift
  say "== $name =="
  if "$@" >>"$log" 2>&1; then
    pass=$((pass+1)); say "PASS: $name"
  else
    fail=$((fail+1)); say "FAIL: $name (see $log)"
  fi
}
block() { blocked=$((blocked+1)); say "BLOCKED: $*"; }
structure() {
  local path
  for path in src/dns/{mod,packet,transport,udp,tcp}.rs tests/transport_test.rs \
    examples/transport_probe.rs scripts/check_stage2.sh scripts/mock_dns_server.py \
    scripts/check_transport_smoke.py scripts/check_mock_fixture.py docs/STAGE3_TRANSPORT.md; do
    [[ -f "$path" ]] || { printf 'Missing: %s\n' "$path"; return 1; }
  done
  grep -Eq '^[[:space:]]*pub mod transport;' src/dns/mod.rs
}

say "Rusif Stage 3 readiness"
say "Timestamp UTC: $(date -u +'%Y-%m-%dT%H:%M:%SZ')"
say "Scope: UDP/TCP/automatic fallback. All automated DNS traffic is loopback-only."
check "Stage 3 file structure" structure
if ! command -v python3 >/dev/null 2>&1; then
  block "Python 3 is required for mock fixture and smoke checks"
else
  check "Independent loopback mock fixture validation" python3 scripts/check_mock_fixture.py
fi
if ! command -v rustc >/dev/null 2>&1 || ! command -v cargo >/dev/null 2>&1; then
  block "Rust compiler and Cargo required"
elif [[ ! -f Cargo.lock ]]; then
  block "Cargo.lock missing; finish Stage 2 first"
else
  check "Stage 2 regression gate (includes all Rust targets)" bash scripts/check_stage2.sh
  check "Focused Stage 3 transport tests" cargo test --locked --test transport_test
  if command -v python3 >/dev/null 2>&1; then
    check "Actual Rust example / loopback transport smoke tests" python3 scripts/check_transport_smoke.py
  fi
fi
say "Summary: $pass PASS | $fail FAIL | $blocked BLOCKED"
if (( fail > 0 || blocked > 0 )); then
  say "Stage 3: NOT READY"
  exit 1
fi
say "Stage 3: READY (single DNS attempt over UDP/TCP with auto fallback)"
