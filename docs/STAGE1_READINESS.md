# Rusif — Day 1 / Stage 1
## Complete Project Readiness

**Target:** fondasi project dalam kurang lebih 60 menit setelah Rust toolchain dan dependency tersedia.  
**Milestone:** Rust workspace, local web server, three-color UI, authoritative scan-plan validator, versioned HTTP contract, unit/integration test suite, CI dan readiness gate.  
**Status:** starter kit; belum menjadi DNS measurement engine.

## 1. Persiapan environment (0–10 menit)

Gunakan Linux/WSL atau macOS dengan Bash, stable Rust, Cargo, rustfmt, Clippy, Git, dan Python 3. Node.js opsional untuk menjalankan unit test logika frontend; aplikasi tidak memerlukan npm, Node server atau React. Internet diperlukan saat Cargo mengambil dependency untuk pertama kalinya.

```bash
git --version
rustc --version
cargo --version
cargo fmt --version
cargo clippy --version
python3 --version
```

Jika Rust belum tersedia, gunakan instruksi instalasi resmi di https://rustup.rs/. Jika memakai Rustup, buka terminal baru atau muat environment Cargo, lalu:

```bash
source "$HOME/.cargo/env"
rustup update stable
rustup default stable
rustup component add rustfmt clippy
```

Perintah ini tidak perlu jika toolchain sudah benar. Python 3 diperlukan untuk smoke test HTTP. Curl opsional untuk uji manual. Wireshark baru diperlukan Stage 3.

## 2. Extract dan inisialisasi repository (10–15 menit)

Setelah unduh ZIP, sesuaikan lokasi arsip:

```bash
mkdir -p ~/workspace
cd ~/workspace
unzip ~/Downloads/Rusif_Stage01_Readiness.zip
cd Rusif_Stage01/rusif
pwd
ls -la
git init -b main
```

Jangan menimpa repository NusaResolve atau Rust project lama. Ini fondasi Rusif baru. Jika Git belum memiliki identitas, atur di repo ini:

```bash
git config user.name "Nama Kamu"
git config user.email "email-kamu@example.com"
```

Gunakan identitas milikmu, bukan contoh.

## 3. Dependency, lockfile dan kompilasi (15–25 menit)

`Cargo.toml` sudah tersedia. Jangan mengulangi cargo new atau cargo add.

```bash
cargo generate-lockfile
cargo fmt --all
cargo check --locked --all-targets
```

Rust tidak tersedia di environment pembuatan, sehingga lockfile tidak dapat dihasilkan secara sah. Buat dan commit Cargo.lock secara lokal, jangan menggunakan lockfile fiktif. Waktu pertama kali mengunduh dependency bisa melebihi timebox.

| Crate | Peran |
|---|---|
| axum 0.8 | HTTP routes, JSON, local web server |
| tokio 1 | Async runtime dan network transport mendatang |
| clap 4 | CLI serve + plan |
| serde / serde_json | Kontrak data |
| anyhow / thiserror | Context dan structured validation error |
| hickory-proto 0.25 | Dipersiapkan untuk DNS codec Stage 2 |
| rand 0.9 | Dipersiapkan untuk transaction ID |
| csv 1 | Dipersiapkan untuk ekspor sampel Day 2 |
| tower 0.5 (dev) | In-process API tests |

## 4. Pelajari fondasi

```text
src/main.rs              command entrypoint, loopback server, CLI JSON plan
src/cli.rs               serve --port dan plan --config
src/config.rs            domain/resolver/limit validation
src/models.rs            ScanConfig, ScanPlan, QueryJob, DnsSample
src/error.rs             structured validation error
src/api/routes.rs        HTTP routes and same-origin guard
src/api/state.rs         placeholder for future report/active-scan state
src/dns/                 placeholders for DNS codec and UDP/TCP
src/engine/              placeholders for scheduling and analytics
src/report/              placeholders for JSON/CSV measurement reports
web/                     embedded HTML, CSS and vanilla JS
tests/                   28 authored Rust tests
scripts/                 readiness, HTTP smoke and optional UI tests
docs/                    architecture, design, experiment/methodology
examples/scan.json       default configuration
```

Stage 1 supports input, server validation, and plan export only. The planned measurement models and placeholder modules are intentional handoff contracts, not hidden implementations.

## 5. Jalankan aplikasi (25–35 menit)

```bash
cargo run --locked -- --help
cargo run --locked -- --version
cargo run --locked -- serve
```

Expected terminal (illustrative):

```text
Rusif 0.1.0 | Stage 1
Open http://127.0.0.1:8080
Plan validation only; no live DNS scanning. Ctrl+C to stop.
```

Open http://127.0.0.1:8080 in your browser. Use the 127.0.0.1 URL rather than a LAN IP or externally exposed endpoint.

If port busy:
```bash
cargo run --locked -- serve --port 8081
```

Open http://127.0.0.1:8081 instead. For the examples below, adjust the URL if using a different port. Stop the server with Ctrl+C.

### Browser manual acceptance

1. Header displays LOCAL / READY, no extra colors.
2. New scan is selected, three example domains and two public resolver presets are enabled, A query type selected.
3. Estimated planned attempts = 3 × 2 × 1 × 5 = **30**.
4. Check AAAA; count updates to **60**.
5. Open Advanced settings and inspect timeout, concurrency and transport.
6. Press Validate plan; server echoes a normalized plan and expressly states no DNS packets sent.
7. Download plan JSON; inspect dry_run=true, stage=1, and planned_attempts.
8. Change the domain field to `https://example.com` and submit. The server must reject it; no stale successful plan displayed.
9. Restore examples, enable Custom resolver, enter a valid literal endpoint such as `127.0.0.1:5353`, then validate.
10. Try over-limit configuration (e.g. 10 domains, two resolvers, A+AAAA, 10 attempts = 400); UI disables validation and backend independently rejects the same configuration.
11. Results shows "No measurements yet"; About shows scope.
12. Resize to a narrow viewport and check there is no horizontal page overflow; inspect keyboard focus and label associations.

No actual resolver needs to be available for Stage 1 validation. Entering a custom local IP does not send packets.

## 6. Uji API dan CLI (35–45 menit)

Open another terminal at the repository root while serve is running.

```bash
curl -sS http://127.0.0.1:8080/api/v1/health
```

Expected health fields:
```json
{
  "name": "Rusif",
  "version": "0.1.0",
  "stage": 1,
  "mode": "local",
  "status": "ready",
  "measurement_enabled": false
}
```

Actual server validation:

```bash
curl -sS -X POST http://127.0.0.1:8080/api/v1/plans \
  -H 'Content-Type: application/json' \
  --data-binary @examples/scan.json
```

Expected 30 planned attempts, dry_run=true. Domain names have a final dot, resolver labels are normalized, and no sample or latency exists.

Verify live endpoint is intentionally disabled:

```bash
curl -i -X POST http://127.0.0.1:8080/api/v1/scans \
  -H 'Content-Type: application/json' -d '{}'
```

Expected **HTTP 501** with measurement_not_available. This is a Stage 1 feature, not a bug.

CLI (no HTTP server needed):

```bash
mkdir -p reports
cargo run --locked --quiet -- plan --config examples/scan.json > reports/stage1_plan.json
cat reports/stage1_plan.json
```

Optional negative CLI:
```bash
cargo run --locked -- plan --config missing.json
echo $?
```

Expect nonzero. All described expectations must be checked locally.

## 7. Quality gate dan test evidence (45–55 menit)

Stop the manual server if desired (automatic smoke test uses another ephemeral port).

```bash
bash scripts/check_stage1.sh
cat reports/stage1_readiness.txt
```

The readiness gate checks repository structure, Git, optional JS syntax and UI logic, toolchain, lockfile, Rust formatting, compilation, Clippy, all automated Rust tests, release build, CLI, and a real HTTP smoke test using the compiled binary. It starts and stops its own local server. No public DNS dependency is required.

Individual commands:

```bash
cargo fmt --all -- --check
cargo check --locked --all-targets
cargo clippy --locked --all-targets --all-features -- -D warnings
cargo test --locked --all-targets
cargo build --locked --release --target-dir target
python3 scripts/check_http.py
```

**Automated tests authored:** 13 config tests, 12 API tests, 3 CLI tests (28 total). These must pass locally; a written test is not proof that it passes. API tests use Axum in-process requests; HTTP smoke uses an actual Rust process and loopback.

Optional frontend logic check:
```bash
node --check web/app.js
node scripts/check_ui_logic.cjs
```
This uses a DOM/fetch test double, verifies HTML IDs, the three authored CSS colors, workload, success/error state and navigation. It does not render the page.

Optional rendered browser test if Python Playwright + Chromium is installed:
```bash
python3 scripts/check_ui_mock.py
```
This uses a local **mock HTTP fixture**, not Rust or DNS packets. It tests browser behavior and creates mock-labeled screenshots. It is separate from the real Rust API smoke test. On systems with Playwright's own browser use that installed browser, or export CHROMIUM_PATH to a working Chromium executable. If none is available, do the manual browser checklist.

Expected final gate:
```text
Stage 1: READY (local UI and dry-run configuration only)
```

Never mark this as READY when the script reports FAIL or BLOCKED. Optional Node skip is allowed because frontend has no Node build dependency.

## 8. Local boundaries

- Backend listens only on 127.0.0.1. Do not bind to all interfaces or expose a public tunnel.
- API validates Host and Origin when present; no permissive CORS, JSON only and 16 KiB body cap for plan.
- UI uses textContent for data, no external assets or inline scripts.
- Workload max 200 planned attempts; 10 domains, 4 resolver maximum via REST API (UI offers two presets plus one custom), 1–10 attempts, 1–8 concurrency, 100–5000 ms timeout, 90 s planned overall budget.
- Hostnames, duplicate resolvers, malformed addresses, wildcard/multicast/IPv4 broadcast and zero ports are rejected.
- No DNS transmission, report history, authenticated users, database, cloud hosting or faux metrics.
- Future public mode must restrict resolvers and egress, enforce quotas/access control, isolate reports and accurately label measurement vantage point.

## 9. Commit (55–60 menit)

Only after mandatory checks succeed:

```bash
git add .
git diff --cached --stat
git commit -m "feat: initialize Rusif local web UI and validated scan planning"
git status --short
git log -1 --oneline
```

Cargo.lock must be tracked. Reports are ignored. Do not mark future DNS tests as passed.

Optional after creating your own empty GitHub repo:
```bash
git remote add origin https://github.com/USERNAME/rusif.git
git push -u origin main
```
Replace USERNAME, do not push over an unrelated project, and verify GitHub Actions after push. No remote is created automatically.

## 10. Stage 1 acceptance checklist

- [ ] Git, Rust, Cargo, rustfmt, Clippy and Python 3 installed.
- [ ] Cargo.lock generated and committed.
- [ ] Formatting, compilation, Clippy and all 28 Rust tests PASS.
- [ ] Release executable starts and health endpoint correct.
- [ ] Web assets load under local security headers.
- [ ] Default estimate = 30, A+AAAA = 60.
- [ ] REST plan validation and JSON download work.
- [ ] Invalid payload returns 400, cross-origin blocked.
- [ ] Live scan explicitly disabled and Results honestly empty.
- [ ] Custom resolver form, navigation, keyboard focus/mobile verified.
- [ ] Real HTTP smoke PASS.
- [ ] Stage 1 readiness gate READY.
- [ ] Git commit succeeds.

## 11. Troubleshooting

| Failure | Action |
|---|---|
| rustc/cargo not found | Install Rust stable and reload shell |
| lockfile missing | cargo generate-lockfile |
| Cargo download fails | Check access to crates.io; retry on permitted network |
| fmt check fails | cargo fmt --all then rerun the gate |
| Port busy | cargo run --locked -- serve --port 8081 |
| 403 host error | Use http://127.0.0.1:PORT, not LAN/public address |
| Backend offline | Start Rusif server, reload browser |
| Invalid JSON / 400 | Check body shape, field names and limits |
| 501 on scans | Expected at Stage 1 |
| Node missing | Optional UI logic test skipped; still manually inspect browser |
| Browser fixture cannot launch | Install working Playwright Chromium or set CHROMIUM_PATH |
| Rust test failure | Inspect exact test output via cargo test -- --nocapture |

## 12. Handoff to Stage 2

Keep this project and Git history. In Stage 2, implement src/dns/packet.rs using Hickory Proto:
- Construct DNS query (random ID, recursion requested, A/AAAA).
- Encode binary wire format and decode response.
- Validate response identity, QR, question, and record type.
- Extract RCODE, TC flag, records and TTL.
- Add deterministic packet fixtures/tests.

Transport sockets and actual measurement start Stage 3. Stage 1 is ready only after local quality gate passes.

## 13. Authoring verification disclosure

Source, UI, tests and scripts are prepared. Rust compiler and Cargo were unavailable in the authoring environment, so Rust compilation, dependency resolution, Rust execution, 28 tests and CI have not been verified. Cargo.lock must be generated locally. JavaScript syntax and DOM/fetch fixture logic were executed successfully. The optional browser render could not run because the installed Chromium launcher referenced a missing executable. No visual screenshot or Rust runtime PASS is fabricated.
