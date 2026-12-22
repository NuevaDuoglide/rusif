# Stage 10 — Repository and release

## Generate curated evidence

After Stage 9 passed, with the same Playwright environment active:

```bash
python3 scripts/prepare_stage10_release.py prepare reports/stage9/wifi
```

The command validates the public capture offline, reads the successful
Stage 8 browser evidence, copies four existing PNG screenshots, records
image hashes, and copies the public bundle (omitting the server log).
It fills the README table with actual pooled results and pins the
installed Playwright version for CI. The generated files have no
synthetic DNS timings. If a destination conflicts, preparation stops
rather than overwriting it.

Review the public bundle and screenshots before committing. Evidence
contains real DNS observations and operator-labelled network data. If
you need revised evidence, use a fresh neutral-label Stage 9 capture and
review the conflicting generated files before replacing them.

## Final quality gate

```bash
bash scripts/check_stage10.sh
```

The offline checks verify source structure, the locked package version,
README links, evidence checksums and regenerated table, and screenshot
dimensions/hashes. The regression gate invokes Stage 9 with the copied
public evidence, which invokes Stage 8 through Stage 1 and a new local
two-round fixture experiment. The production CLI is checked from the
locked release binary. The gate issues no public DNS measurement traffic.

Four outer PASS results mean the local release gate is ready. CI is
configured to run that same gate on push and pull request. CI results
must be observed after pushing before claiming a green hosted run.

## Finalize Git

Commit the documentation, workflow, scripts, curated evidence, screenshot
manifest and pinned QA dependency. Keep Cargo.lock tracked; do not add
target, reports, or virtual environments. Inspect staged files first.

Push the main branch to the chosen GitHub repository and check the Actions
run. When the release commit is verified, create annotated tag v0.1.0.
Publish release notes from [the version notes](RELEASE_NOTES_v0.1.0.md).
Do not retag an existing release blindly. Public cloud deployment is a
future project with separate operating controls.
