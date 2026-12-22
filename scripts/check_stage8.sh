#!/usr/bin/env bash
# Full local QA. The previous gate already validates all Rust targets.
set -uo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.." || exit 1
mkdir -p reports || exit 1
log="reports/stage8_readiness.txt"
: > "$log" || exit 1
pass=0; fail=0; blocked=0
say() { printf '%s\n' "$*" | tee -a "$log"; }
check() {
  local name="$1"; shift
  say "== $name =="
  if "$@" >>"$log" 2>&1; then
    pass=$((pass+1)); say "PASS: $name"
    return 0
  else
    fail=$((fail+1)); say "FAIL: $name (see $log)"
    return 1
  fi
}
block() { blocked=$((blocked+1)); say "BLOCKED: $*"; }
structure() {
  local file
  for file in Cargo.toml src/{lib,main}.rs src/report/{analytics,csv,json}.rs web/{index.html,app.css,app.js} scripts/{check_stage7.sh,check_stage7_live.py,check_ui_mock.py,mock_dns_server.py,check_stage8_live.py} docs/STAGE8_QA.md; do
    [[ -f "$file" ]] || { printf 'Missing: %s\n' "$file"; return 1; }
  done
}
syntax() {
  bash -n scripts/check_stage8.sh || return
  python3 -E - <<'PY'
import ast
from pathlib import Path
ast.parse(Path("scripts/check_stage8_live.py").read_text())
print("Stage 8 syntax OK")
PY
}
say "Rusif Stage 8 readiness"
say "Timestamp UTC: $(date -u +'%Y-%m-%dT%H:%M:%SZ')"
say "Scope: full regression, real HTTP QA, rendered keyboard and responsive UI. Automated DNS loopback-only."
rm -f reports/stage8_{http,browser}_evidence.json reports/stage8_{configuration,timeout,results_1440,results_768,results_390}.png reports/stage8_server.log
structure_ok=no
if check "QA file structure" structure; then structure_ok=yes; fi
python_ok=no
if command -v python3 >/dev/null 2>&1; then
  if check "QA shell and Python syntax" syntax; then python_ok=yes; fi
else
  block "Python 3 required"
fi
if ! command -v cargo >/dev/null 2>&1 || ! command -v rustc >/dev/null 2>&1; then
  block "Rust compiler and Cargo required"
elif [[ ! -f Cargo.lock ]]; then
  block "Cargo.lock missing; complete previous stages"
elif [[ "$structure_ok" == yes && "$python_ok" == yes ]]; then
  if check "Full Stage 7 regression (includes Stage 1-6, fmt, Clippy, tests and release build)" bash scripts/check_stage7.sh; then
    check "Production HTTP boundary and recovery QA" python3 -E scripts/check_stage8_live.py http || true
    check "Production browser keyboard, responsive layout and failure recovery QA" python3 -E scripts/check_stage8_live.py browser || true
  else
    say "Live QA not attempted because full regression did not pass."
  fi
fi
say "Summary: $pass PASS | $fail FAIL | $blocked BLOCKED"
if (( fail > 0 || blocked > 0 || pass != 5 )); then
  say "Stage 8: NOT READY"
  exit 1
fi
say "Stage 8: READY (local quality assurance)"
