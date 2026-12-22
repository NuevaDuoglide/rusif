#!/usr/bin/env bash
set -uo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.." || exit 1
mkdir -p reports || exit 1
log="reports/stage6_readiness.txt"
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
optional_skip() { skip=$((skip+1)); say "SKIP: $*"; }
structure() {
  local path
  for path in web/{index.html,app.css,app.js} src/api/routes.rs scripts/{check_stage5.sh,check_ui_logic.cjs,check_ui_mock.py,check_ui_live.py} docs/STAGE6_UI.md; do
    [[ -f "$path" ]] || { printf 'Missing: %s\n' "$path"; return 1; }
  done
  grep -q 'id="run-button"' web/index.html && grep -q '/api/v1/scans' web/app.js
}
python_syntax() {
  python3 - <<'PY'
import ast
from pathlib import Path
for name in ("check_ui_mock.py", "check_ui_live.py"):
    ast.parse(Path("scripts",name).read_text())
print("Browser test scripts parse successfully")
PY
}
browser_available() {
  python3 - <<'PY'
import sys
sys.dont_write_bytecode=True
sys.path.insert(0,"scripts")
from playwright.sync_api import sync_playwright
from check_ui_mock import launch_args
with sync_playwright() as p:
    browser=p.chromium.launch(**launch_args(p))
    browser.close()
PY
}
say "Rusif Stage 6 readiness"
say "Timestamp UTC: $(date -u +'%Y-%m-%dT%H:%M:%SZ')"
say "Scope: interactive dashboard, mock browser behavior, actual Rust browser scan on loopback."
rm -f reports/stage6_live_{configuration,results,mobile}.png reports/stage6_live_{loopback,evidence}.json reports/stage6_mock_{scan_desktop,results_desktop,results_mobile}.png
check "Stage 6 file structure" structure
if command -v node >/dev/null 2>&1; then
  check "JavaScript syntax and DOM/fetch regression" bash -c 'node --check web/app.js && node scripts/check_ui_logic.cjs'
else
  optional_skip "Node.js missing; browser tests still required"
fi
browser_ok=no
if ! command -v python3 >/dev/null 2>&1; then
  block "Python 3 needed for rendered browser tests"
else
  check "Python browser script syntax" python_syntax
  say "== Browser availability =="
  if browser_available >>"$log" 2>&1; then
    browser_ok=yes
    pass=$((pass+1)); say "PASS: browser availability"
    check "Rendered UI with deterministic mock HTTP API" python3 scripts/check_ui_mock.py
  else
    block "Playwright/Chromium unavailable or failed to start; install/fix browser and retry"
  fi
fi
if ! command -v rustc >/dev/null 2>&1 || ! command -v cargo >/dev/null 2>&1; then
  block "Rust compiler and Cargo required"
elif [[ ! -f Cargo.lock ]]; then
  block "Cargo.lock missing; finish previous stages first"
else
  if bash scripts/check_stage5.sh >>"$log" 2>&1; then
    pass=$((pass+1)); say "PASS: Stage 5 regression (includes Stage 1–4)"
    if [[ "$browser_ok" == yes ]]; then
      check "Actual browser + Rust release + loopback DNS" python3 scripts/check_ui_live.py
    fi
  else
    fail=$((fail+1)); say "FAIL: Stage 5 regression (see $log)"
    say "Actual browser/Rust smoke not attempted because the release regression failed."
  fi
fi
say "Summary: $pass PASS | $fail FAIL | $blocked BLOCKED | $skip optional SKIP"
if ((fail>0 || blocked>0)); then
  say "Stage 6: NOT READY"
  exit 1
fi
say "Stage 6: READY (interactive dashboard and actual local DNS scan)"
