#!/usr/bin/env python3
"""Launch the actual Rust example against loopback-only DNS fixtures."""
import json
from pathlib import Path
import subprocess

import sys

sys.dont_write_bytecode = True

from mock_dns_server import mock_resolver

ROOT = Path(__file__).resolve().parents[1]
REPORTS = ROOT / "reports"


def probe(fixture, mode, qtype, expected, fallback, report):
    with mock_resolver(fixture) as port:
        proc = subprocess.run(
            [
                "cargo", "run", "--locked", "--quiet", "--example", "transport_probe", "--",
                "--resolver", f"127.0.0.1:{port}", "--domain", "example.com",
                "--qtype", qtype, "--mode", mode, "--timeout-ms", "1000",
            ],
            cwd=ROOT, capture_output=True, text=True, timeout=120,
        )
    if proc.returncode != 0:
        raise RuntimeError(f"probe failed: {proc.stderr}\n{proc.stdout}")
    data = json.loads(proc.stdout)
    attempt = data["attempt"]
    assert data["stage"] == 3 and data["network_io"] is True
    assert attempt["outcome"] == "response" and attempt["tcp_fallback"] is fallback
    assert attempt["response"]["observed_addresses"] == [expected]
    assert attempt["initial_transport"] == ("tcp" if mode == "tcp" else "udp")
    assert attempt["final_transport"] == ("tcp" if fallback or mode == "tcp" else "udp")
    data["evidence_type"] = "loopback_mock_dns_fixture"
    REPORTS.mkdir(exist_ok=True)
    (REPORTS / report).write_text(json.dumps(data, indent=2) + "\n")
    print(f"PASS: {report} ({mode}, {fixture}, {qtype})")


def main():
    probe("full", "udp", "A", "192.0.2.10", False, "stage3_udp_mock.json")
    probe("full", "tcp", "AAAA", "2001:db8::10", False, "stage3_tcp_mock.json")
    probe("truncate", "auto", "A", "192.0.2.10", True, "stage3_auto_mock.json")
    print("TRANSPORT SMOKE: PASS (actual Rust sockets, loopback fixture responses only)")


if __name__ == "__main__":
    main()
