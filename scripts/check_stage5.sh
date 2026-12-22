#!/usr/bin/env bash
set -uo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.." || exit 1
mkdir -p reports || exit 1
log="reports/stage5_readiness.txt"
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
  for path in src/api/{mod,state,routes}.rs src/engine/scheduler.rs tests/{api,scan_api}_test.rs \
    scripts/{check_stage4.sh,check_http.py,check_scan_api_smoke.py,mock_dns_server.py} \
    docs/STAGE5_API.md configs/stage4_loopback.json; do
    [[ -f "$path" ]] || { printf 'Missing: %s\n' "$path"; return 1; }
  done
  grep -q 'post(start_scan)' src/api/routes.rs
}
syntax_checks() {
  python3 - <<'PY'
import ast
from pathlib import Path
for name in ("check_http.py", "check_scan_api_smoke.py", "check_ui_mock.py"):
    ast.parse(Path("scripts", name).read_text())
print("Python scripts parse successfully")
PY
}
say "Rusif Stage 5 readiness"
say "Timestamp UTC: $(date -u +'%Y-%m-%dT%H:%M:%SZ')"
say "Scope: local Axum scan API, single-run guard, retained report; automated DNS traffic loopback only."
rm -f reports/stage5_api_multi_mock.json reports/stage5_api_timeout_mock.json reports/stage5_api_evidence.json
check "Stage 5 file structure" structure
if ! command -v python3 >/dev/null 2>&1; then
  block "Python 3 required for HTTP smoke"
else
  check "Python script syntax" syntax_checks
  check "Independent DNS fixture validation" python3 scripts/check_mock_fixture.py
fi
if ! command -v rustc >/dev/null 2>&1 || ! command -v cargo >/dev/null 2>&1; then
  block "Rust compiler and Cargo required"
elif [[ ! -f Cargo.lock ]]; then
  block "Cargo.lock missing; finish previous stages first"
else
  check "Stage 4 regression (includes Stage 1–3 and all current Rust tests/Clippy)" bash scripts/check_stage4.sh
  check "Focused Stage 5 API tests" cargo test --locked --test scan_api_test
  check "Focused report bound and permit tests" cargo test --locked --lib api::state::tests
  if command -v python3 >/dev/null 2>&1; then
    check "Actual Rust release HTTP scan smoke" python3 scripts/check_scan_api_smoke.py
  fi
fi
say "Summary: $pass PASS | $fail FAIL | $blocked BLOCKED"
if (( fail > 0 || blocked > 0 )); then
  say "Stage 5: NOT READY"
  exit 1
fi
say "Stage 5: READY (local HTTP scans and retained reports)"
