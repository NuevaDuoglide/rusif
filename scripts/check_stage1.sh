#!/usr/bin/env bash
# Run after: cargo generate-lockfile; cargo fmt --all
set -uo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.." || exit 1
mkdir -p reports || exit 1
log="reports/stage1_readiness.txt"
: > "$log" || exit 1

pass=0
fail=0
blocked=0
skip=0
say() { printf '%s\n' "$*" | tee -a "$log"; }
check() {
  local title="$1"; shift
  say "== $title =="
  if "$@" >>"$log" 2>&1; then
    pass=$((pass + 1))
    say "PASS: $title"
  else
    fail=$((fail + 1))
    say "FAIL: $title (see $log)"
  fi
}
block() { blocked=$((blocked + 1)); say "BLOCKED: $*"; }
optional_skip() { skip=$((skip + 1)); say "SKIP: $*"; }
structure() {
  local path
  for path in Cargo.toml src/main.rs src/lib.rs src/config.rs src/models.rs src/error.rs src/cli.rs \
    src/api/routes.rs src/api/mod.rs src/api/state.rs src/dns/{mod,packet,udp,tcp}.rs \
    src/engine/{mod,scheduler,metrics,consistency}.rs src/report/{mod,json,csv}.rs \
    web/index.html web/app.css web/app.js examples/domains.txt examples/scan.json \
    tests/{config,api,cli}_test.rs scripts/check_http.py scripts/check_ui_logic.cjs \
    docs/STAGE1_READINESS.md docs/design-system.md docs/architecture.md .github/workflows/ci.yml \
    README.md LICENSE .gitignore; do
    [[ -f "$path" ]] || { printf 'Missing: %s\n' "$path"; return 1; }
  done
}
say "Rusif Stage 1 readiness"
say "Timestamp UTC: $(date -u +'%Y-%m-%dT%H:%M:%SZ')"
say "Scope: local web shell and dry-run compatibility; all current Rust tests (loopback DNS permitted)."
check "Repository structure" structure
check "Git" git --version
if command -v node >/dev/null 2>&1; then
  check "JavaScript syntax" node --check web/app.js
  check "UI logic (DOM/fetch fixture)" node scripts/check_ui_logic.cjs
else
  optional_skip "Node.js unavailable; optional UI logic test not executed"
fi

if ! command -v rustc >/dev/null 2>&1 || ! command -v cargo >/dev/null 2>&1; then
  block "Rust compiler and Cargo required"
elif [[ ! -f Cargo.lock ]]; then
  block "Cargo.lock missing; run cargo generate-lockfile"
else
  check "Rust compiler" rustc --version
  check "Cargo" cargo --version
  check "Formatting" cargo fmt --all -- --check
  check "Compilation" cargo check --locked --all-targets
  check "Clippy" cargo clippy --locked --all-targets --all-features -- -D warnings
  check "Automated Rust tests" cargo test --locked --all-targets
  check "Release build" cargo build --locked --release --target-dir target
  check "CLI help" cargo run --locked --quiet -- --help
  check "CLI JSON dry run" cargo run --locked --quiet -- plan --config examples/scan.json
  if command -v python3 >/dev/null 2>&1; then
    check "Actual Rust HTTP smoke test" python3 scripts/check_http.py
  else
    block "Python 3 required for local HTTP smoke test"
  fi
fi
say "Summary: $pass PASS | $fail FAIL | $blocked BLOCKED | $skip optional SKIP"
if ((fail > 0 || blocked > 0)); then
  say "Stage 1: NOT READY"
  exit 1
fi
say "Stage 1: READY (local UI and dry-run configuration compatibility)"
