#!/usr/bin/env bash
# Readiness uses deterministic loopback traffic and verifies saved public evidence offline.
set -uo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.." || exit 1
mkdir -p reports || exit 1
log="reports/stage9_readiness.txt"
: > "$log" || exit 1
bundle="${1:-reports/stage9/wifi}"
pass=0; fail=0; blocked=0
say() { printf '%s\n' "$*" | tee -a "$log"; }
check() {
  local name="$1"; shift
  say "== $name =="
  if "$@" >>"$log" 2>&1; then
    pass=$((pass+1)); say "PASS: $name"; return 0
  else
    fail=$((fail+1)); say "FAIL: $name (see $log)"; return 1
  fi
}
block() { blocked=$((blocked+1)); say "BLOCKED: $*"; }
structure() {
  local file
  for file in Cargo.toml src/report/{analytics,csv,json}.rs scripts/{check_stage8.sh,run_stage9_experiment.py,mock_dns_server.py} docs/STAGE9_EXPERIMENTS.md; do
    [[ -f "$file" ]] || { printf 'Missing: %s\n' "$file"; return 1; }
  done
}
selftest() {
  bash -n scripts/check_stage9.sh || return
  python3 -E scripts/run_stage9_experiment.py self-test
}
loopback() {
  local scratch
  scratch="$(mktemp -d reports/stage9_qa.XXXXXX)" || return 1
  python3 -E scripts/run_stage9_experiment.py run --profile loopback --network-label fixture --output "$scratch/capture" &&
    python3 -E scripts/run_stage9_experiment.py verify "$scratch/capture" --profile loopback
}
say "Rusif Stage 9 readiness"
say "Timestamp UTC: $(date -u +'%Y-%m-%dT%H:%M:%SZ')"
say "Scope: full Stage 8 regression, repeatable loopback capture, offline public evidence verification."
struct_ok=no; python_ok=no
if check "Stage 9 file structure" structure; then struct_ok=yes; fi
if command -v python3 >/dev/null 2>&1; then
  if check "Experiment script and pure calculation tests" selftest; then python_ok=yes; fi
  if [[ -f "$bundle/manifest.json" ]]; then
    check "Saved public experiment integrity (offline)" python3 -E scripts/run_stage9_experiment.py verify "$bundle" --profile public || true
  else
    block "Public experiment missing at $bundle; run the public profile explicitly before readiness"
  fi
else
  block "Python 3 required"
fi
if ! command -v cargo >/dev/null 2>&1 || ! command -v rustc >/dev/null 2>&1; then
  block "Rust compiler and Cargo required"
elif [[ ! -f Cargo.lock ]]; then
  block "Cargo.lock missing; complete earlier stages"
elif [[ "$struct_ok" == yes && "$python_ok" == yes ]]; then
  if check "Full Stage 8 regression (includes Stage 1-7)" bash scripts/check_stage8.sh; then
    check "Actual two-round loopback experiment and offline reconciliation" loopback || true
  else
    say "Loopback experiment not attempted because Stage 8 failed."
  fi
fi
say "Summary: $pass PASS | $fail FAIL | $blocked BLOCKED"
if ((fail > 0 || blocked > 0 || pass != 5)); then
  say "Stage 9: NOT READY"
  exit 1
fi
say "Stage 9: READY (reproducible DNS experiment evidence)"
