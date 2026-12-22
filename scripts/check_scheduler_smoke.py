#!/usr/bin/env python3
"""Run the actual Rust scan example against several loopback fixtures."""
from contextlib import ExitStack
import json
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory

sys.dont_write_bytecode = True
from mock_dns_server import mock_resolver

ROOT = Path(__file__).resolve().parents[1]


def execute(modes, attempts, budget_ms, timeout_ms, expected_exit, filename):
    with ExitStack() as stack:
        ports = [stack.enter_context(mock_resolver(mode)) for mode in modes]
        temp = Path(stack.enter_context(TemporaryDirectory()))
        config = {
            "domains": ["example.com"],
            "resolvers": [{"name": mode, "endpoint": f"127.0.0.1:{port}"} for mode, port in zip(modes, ports)],
            "qtypes": ["A", "AAAA"] if expected_exit == 0 else ["A"],
            "attempts": attempts,
            "timeout_ms": timeout_ms,
            "concurrency": len(modes),
            "transport": "auto",
        }
        path = temp / "scan.json"
        path.write_text(json.dumps(config))
        proc = subprocess.run(
            ["cargo", "run", "--locked", "--quiet", "--example", "scan_probe", "--",
             "--config", str(path), "--budget-ms", str(budget_ms)],
            cwd=ROOT, capture_output=True, text=True, timeout=180,
        )
        if proc.returncode != expected_exit:
            raise RuntimeError(f"expected exit {expected_exit}, got {proc.returncode}\n{proc.stderr}\n{proc.stdout}")
        data = json.loads(proc.stdout)
    run = data["run"]
    counts = run["counts"]
    assert data["stage"] == 4 and run["stage"] == 4
    assert run["status"] == ("complete" if expected_exit == 0 else "partial")
    assert counts["planned"] == len(run["samples"]) == run["plan"]["planned_attempts"]
    assert counts["planned"] == counts["completed"] + counts["budget_cancelled"] + counts["not_started"] + counts["engine_errors"]
    assert counts["started"] == counts["completed"] + counts["budget_cancelled"] + counts["engine_errors"]
    assert counts["engine_errors"] == 0
    assert run["peak_in_flight"] <= run["effective_concurrency"] <= config["concurrency"]
    assert [s["sequence"] for s in run["samples"]] == list(range(1, counts["planned"] + 1))
    summaries = {s["resolver"]["name"]: s for s in data["resolver_summaries"]}
    if expected_exit == 0:
        # Complete means all jobs returned an outcome, not that every resolver replied.
        assert counts["completed"] == counts["planned"] == 24
        assert summaries["full"]["valid_replies"] == 6
        assert summaries["truncate"]["valid_replies"] == 6
        assert summaries["truncate"]["tcp_fallbacks"] == 6
        assert summaries["nxdomain"]["rcodes"] == {"NXDOMAIN": 6}
        assert summaries["nxdomain"]["address_replies"] == 0
        assert summaries["silent"]["timeouts"] == 6
        assert summaries["silent"]["latency"] is None
        assert all(c["status"] == "different" and c["comparable_resolvers"] == 3 and not c["full_resolver_coverage"] for c in data["comparisons"])
    else:
        assert counts["planned"] == 6
        assert counts["completed"] == 3
        assert counts["budget_cancelled"] == 1
        assert counts["not_started"] == 2
        assert summaries["full"]["reply_rate_pct"] == 100.0
        assert summaries["silent"]["reply_rate_pct"] is None
        assert summaries["silent"]["timeouts"] == 0
    data["evidence_type"] = "loopback_mock_dns_fixture"
    path = ROOT / "reports" / filename
    path.parent.mkdir(exist_ok=True)
    path.write_text(json.dumps(data, indent=2) + "\n")
    print(f"PASS: {filename} ({counts})")


def main():
    execute(["full", "truncate", "nxdomain", "silent"], 3, 90000, 700, 0, "stage4_multi_mock.json")
    execute(["full", "silent"], 3, 1500, 5000, 2, "stage4_partial_mock.json")
    print("SCHEDULER SMOKE PASS (actual Rust engine, loopback only)")


if __name__ == "__main__":
    main()
