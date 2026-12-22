#!/usr/bin/env bash
# Final source-release gate; public capture is verified offline.
set -uo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.." || exit 1
mkdir -p reports || exit 1
log=reports/stage10_readiness.txt
: > "$log" || exit 1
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
  for file in Cargo.toml Cargo.lock LICENSE README.md CHANGELOG.md CONTRIBUTING.md SECURITY.md \
    .github/workflows/ci.yml requirements-qa.txt \
    docs/{architecture,methodology,experiment,design-system,STAGE10_RELEASE,RELEASE_NOTES_v0.1.0}.md \
    docs/evidence/public/manifest.json docs/screenshots/gallery-manifest.json \
    scripts/{check_stage9.sh,prepare_stage10_release.py}; do
    [[ -f "$file" ]] || { printf 'Missing: %s\n' "$file"; return 1; }
  done
  git ls-files --error-unmatch Cargo.lock >/dev/null || return
  grep -q '^version = "0.1.0"' Cargo.toml || return
  grep -q '^license = "MIT"' Cargo.toml || return
  git diff --check && git diff --cached --check
}
evidence() {
  bash -n scripts/check_stage10.sh || return
  python3 -E scripts/prepare_stage10_release.py verify
}
cli() {
  local binary=target/release/rusif
  [[ -x "$binary" ]] || { echo "Release binary missing"; return 1; }
  [[ "$("$binary" --version)" == "rusif 0.1.0" ]] || return 1
  "$binary" plan --config examples/scan.json > reports/stage10_release_plan.json || return
  python3 -E - <<'PY'
import json
with open("reports/stage10_release_plan.json") as stream:
    plan = json.load(stream)
assert plan["dry_run"] is True
assert plan["planned_attempts"] == 30
print("Release CLI 0.1.0 and validated offline plan OK")
PY
}
say "Rusif Stage 10 readiness"
say "Timestamp UTC: $(date -u +'%Y-%m-%dT%H:%M:%SZ')"
say "Scope: source release, docs and curated evidence, full regression (automated DNS loopback-only)."
rm -f reports/stage10_release_plan.json
struct_ok=no; evidence_ok=no
if check "Release repository, version and tracked lockfile" structure; then struct_ok=yes; fi
if command -v python3 >/dev/null 2>&1; then
  if check "Curated evidence, README metrics, gallery and internal links" evidence; then evidence_ok=yes; fi
else
  block "Python 3 required"
fi
if ! command -v cargo >/dev/null 2>&1 || ! command -v rustc >/dev/null 2>&1; then
  block "Rust compiler and Cargo required"
elif [[ "$struct_ok" == yes && "$evidence_ok" == yes ]]; then
  if check "Full Stage 9 regression (includes Stage 1-8)" bash scripts/check_stage9.sh docs/evidence/public; then
    check "Locked release binary version and offline CLI plan" cli || true
  else
    say "CLI release check not attempted because the full regression failed."
  fi
fi
say "Summary: $pass PASS | $fail FAIL | $blocked BLOCKED"
if ((fail > 0 || blocked > 0 || pass != 4)); then
  say "Stage 10: NOT READY"
  exit 1
fi
say "Stage 10: READY (v0.1.0 source release)"
