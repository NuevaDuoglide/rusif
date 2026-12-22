#!/usr/bin/env bash
set -uo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.." || exit 1
mkdir -p reports || exit 1
log="reports/stage7_readiness.txt"
: > "$log" || exit 1
pass=0; fail=0; blocked=0; skip=0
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
  for path in src/report/{mod,analytics,json,csv}.rs src/api/{routes,state}.rs tests/{report,report_api}_test.rs scripts/{check_stage6.sh,check_stage7_live.py,check_ui_logic.cjs} docs/STAGE7_ANALYTICS.md; do
    [[ -f "$path" ]] || { printf 'Missing: %s\n' "$path"; return 1; }
  done
  grep -q 'samples.csv' src/api/routes.rs && grep -q 'id="download-csv"' web/index.html
}
python_syntax() {
  python3 - <<'PY'
import ast
from pathlib import Path
for name in ("check_stage7_live.py","check_ui_mock.py"):
    ast.parse(Path("scripts",name).read_text())
print("Stage 7 browser/HTTP scripts parse successfully")
PY
}
say "Rusif Stage 7 readiness"
say "Timestamp UTC: $(date -u +'%Y-%m-%dT%H:%M:%SZ')"
say "Scope: derived analytics, canonical report, CSV, browser; automated DNS loopback only."
rm -f reports/stage7_live_report.json reports/stage7_live_samples.csv reports/stage7_live_analytics.png reports/stage7_live_evidence.json
check "Stage 7 file structure" structure
if command -v node >/dev/null 2>&1; then
  check "Analytics and CSV DOM/fetch regression" bash -c 'node --check web/app.js && node scripts/check_ui_logic.cjs'
else
  skip=$((skip+1)); say "SKIP: Node.js unavailable; real browser regression still required"
fi
if command -v python3 >/dev/null 2>&1; then
  check "Python script syntax" python_syntax
else
  block "Python 3 required for HTTP/browser smoke"
fi
if ! command -v rustc >/dev/null 2>&1 || ! command -v cargo >/dev/null 2>&1; then
  block "Rust compiler and Cargo required"
elif [[ ! -f Cargo.lock ]]; then
  block "Cargo.lock missing; finish previous stages first"
else
  regression_ok=no
  say "== Stage 6 regression (includes Stage 1–5) =="
  if bash scripts/check_stage6.sh >>"$log" 2>&1; then
    pass=$((pass+1)); say "PASS: Stage 6 regression"; regression_ok=yes
  else
    fail=$((fail+1)); say "FAIL: Stage 6 regression (see reports/stage6_readiness.txt)"
  fi
  check "Focused analytics and CSV data tests" cargo test --locked --test report_test
  check "Focused CSV HTTP and retention tests" cargo test --locked --test report_api_test
  if [[ "$regression_ok" == yes ]] && command -v python3 >/dev/null 2>&1; then
    check "Actual Rust analytics/CSV and browser smoke" python3 scripts/check_stage7_live.py
  else
    say "Live smoke not attempted because release/browser regression unavailable."
  fi
fi
say "Summary: $pass PASS | $fail FAIL | $blocked BLOCKED | $skip optional SKIP"
if (( fail>0 || blocked>0 )); then
  say "Stage 7: NOT READY"
  exit 1
fi
say "Stage 7: READY (canonical report, analytics and CSV exports)"
