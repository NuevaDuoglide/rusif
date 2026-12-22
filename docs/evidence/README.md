# Published measurement evidence

The [public experiment bundle](public/summary.md) is copied byte for byte
from a completed, verified Stage 9 measurement. It contains request
configurations, validated plans, raw report JSON, exported sample CSV,
manifest and pooled summary. The process log remains local.

The operator supplied the network label. Evidence includes UTC timestamps,
observed DNS replies, endpoint addresses and possible transport error
details. The binary hash and recorded Git revision describe the captured
pre-release measurement. Review the files before committing and publishing.

Verify offline:

```bash
python3 scripts/run_stage9_experiment.py verify docs/evidence/public --profile public
```

Checksums are integrity checks, not independent attestations of data
provenance. Do not conflate the public experiment with the deterministic
loopback screenshots in the README.
