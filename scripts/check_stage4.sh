#!/usr/bin/env bash
set -uo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.." || exit 1
mkdir -p reports || exit 1
log="reports/stage4_readiness.txt"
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
  for path in src/engine/{mod,scheduler,metrics,consistency}.rs src/dns/transport.rs \
    tests/scheduler_test.rs examples/scan_probe.rs configs/stage4_{loopback,public_example}.json \
    scripts/{check_stage3.sh,mock_dns_server.py,check_scheduler_smoke.py} docs/STAGE4_SCHEDULER.md; do
    [[ -f "$path" ]] || { printf 'Missing: %s\n' "$path"; return 1; }
  done
  grep -q 'pub async fn run_scan(' src/engine/scheduler.rs
}
static_python() {
  python3 - <<'PY'
import ast, json
from pathlib import Path
ast.parse(Path("scripts/check_scheduler_smoke.py").read_text())
for file in ("stage4_loopback", "stage4_public_example"):
    d = json.loads(Path("configs", file + ".json").read_text())
    assert 1 <= len(d["resolvers"]) <= 4 and 1 <= d["concurrency"] <= 8
    assert len(d["domains"]) * len(d["resolvers"]) * len(d["qtypes"]) * d["attempts"] <= 200
print("Python smoke syntax and JSON fixture shapes checked")
PY
}
say "Rusif Stage 4 readiness"
say "Timestamp UTC: $(date -u +'%Y-%m-%dT%H:%M:%SZ')"
say "Scope: bounded multi-resolver engine. All automated DNS traffic is loopback-only."
# Remove stale reports from this gate only, so a failed run cannot be mistaken for a new pass.
rm -f reports/stage4_multi_mock.json reports/stage4_partial_mock.json
check "Stage 4 file structure" structure
if ! command -v python3 >/dev/null 2>&1; then
  block "Python 3 required for loopback smoke"
else
  check "Smoke script / config syntax" static_python
  check "Independent Stage 3 mock fixture validation" python3 scripts/check_mock_fixture.py
fi
if ! command -v rustc >/dev/null 2>&1 || ! command -v cargo >/dev/null 2>&1; then
  block "Rust compiler and Cargo required"
elif [[ ! -f Cargo.lock ]]; then
  block "Cargo.lock missing; finish previous stages first"
else
  check "Stage 3 regression gate (includes Stage 2 and Stage 1)" bash scripts/check_stage3.sh
  check "Focused Stage 4 scheduler and summary tests" cargo test --locked --test scheduler_test
  if command -v python3 >/dev/null 2>&1; then
    check "Actual Rust multi-resolver and partial-scan smoke" python3 scripts/check_scheduler_smoke.py
  fi
fi
say "Summary: $pass PASS | $fail FAIL | $blocked BLOCKED"
if (( fail > 0 || blocked > 0 )); then
  say "Stage 4: NOT READY"
  exit 1
fi
say "Stage 4: READY (bounded multi-resolver scans and retained outcomes)"
