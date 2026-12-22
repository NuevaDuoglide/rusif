# Reproducible measurement experiment

## Captured evidence

- [Public experiment summary](evidence/public/summary.md)
- [Pooled summary CSV](evidence/public/summary.csv)
- [Capture manifest](evidence/public/manifest.json)
- [Round 1 report](evidence/public/round_01/report.json) · [Round 1 CSV](evidence/public/round_01/samples.csv)
- [Round 2 report](evidence/public/round_02/report.json) · [Round 2 CSV](evidence/public/round_02/samples.csv)

The bundled results are a measured two-resolver observation from the
operator's local network. Dates and network label are recorded in the
manifest. The pre-release binary hash and Git HEAD describe the capture
vantage and code revision, not the final Git tag. The fixture screenshots
in the README illustrate the interface independently of this public run.

## Reproduce

Build with the committed lockfile. Choose a new output directory and a
neutral network label. Two fixed domains (example.com, iana.org), A and
AAAA, two public presets, three attempts and two rounds produce 48 planned
logical jobs. The runner reverses resolver order in round two. Auto
transport uses UDP and TCP fallback. Timeout is 2000 ms, concurrency 2.

```bash
cargo build --locked --release --target-dir target
python3 scripts/run_stage9_experiment.py run \
  --profile public --network-label wifi --allow-public-dns \
  --output reports/stage9/new-wifi
python3 scripts/run_stage9_experiment.py verify reports/stage9/new-wifi --profile public
```

The public profile explicitly sends DNS queries to the chosen endpoints.
Only run it on networks where that measurement is permitted. A loopback
profile uses deterministic full and truncated fixtures instead.

Offline verification of the included evidence:

```bash
python3 scripts/run_stage9_experiment.py verify docs/evidence/public --profile public
```

## Interpretation

Use the counts, rates, valid-latency sample sizes, and per-round raw reports
with the [methodology](methodology.md). Failures and partial coverage are
valid observations; absent valid replies imply missing latency data. State
the limited session duration, network label provenance and uncontrolled
cache/route conditions. The experiment does not establish a general
ranking or causal effect. Full details are in [Stage 9](STAGE9_EXPERIMENTS.md).
