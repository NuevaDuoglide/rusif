# Contributing

Rusif welcomes reproducible bug reports and focused improvements to
measurement correctness, usability and documentation.

## Development environment

Use stable Rust with rustfmt and Clippy, Python 3, Git, Bash, a working
Chromium browser and Node.js for JavaScript checks. The application has no
Node server or frontend build step. Use the committed Cargo.lock.

```bash
rustup component add rustfmt clippy
python3 -m venv .venv
source .venv/bin/activate
python -m pip install -r requirements-qa.txt
python -m playwright install chromium
```

On Linux, install any required system browser libraries. If using a
working system Chromium, set CHROMIUM_PATH to its executable.

## Verification

```bash
cargo fmt --all -- --check
cargo clippy --locked --all-targets --all-features -- -D warnings
cargo test --locked --all-targets
node --check web/app.js
node scripts/check_ui_logic.cjs
bash scripts/check_stage10.sh
```

The final gate includes the earlier stages, locked release compilation,
real local HTTP and Chromium tests, offline evidence reconciliation, and
a fresh loopback experiment. Public measurements are separate opt-in
operator actions. Do not use public DNS as a prerequisite for automated
tests. Use the deterministic fixtures in scripts/mock_dns_server.py.

## Submit a focused change

Explain the behavior, how to reproduce it, the actual tests run, and
remaining limitations. Add or adjust tests when behavior changes. Keep
measurement data semantics compatible, including partial jobs and absent
latency. Preserve the three-color design and keyboard usability.

Do not include credentials, private captures, packet captures, personally
identifying network labels, generated build products or virtual
environments. Read [Security](SECURITY.md) for vulnerability reporting.
