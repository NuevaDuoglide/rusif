#!/usr/bin/env python3
"""Exercise the actual production Axum server and real Rust DNS sockets."""
from concurrent.futures import ThreadPoolExecutor
from contextlib import ExitStack
import json
from pathlib import Path
import socket
import subprocess
import sys
import time
from urllib.error import HTTPError
from urllib.request import ProxyHandler, Request, build_opener

sys.dont_write_bytecode = True
from mock_dns_server import mock_resolver

ROOT = Path(__file__).resolve().parents[1]
BIN = ROOT / "target" / "release" / ("rusif.exe" if sys.platform == "win32" else "rusif")


def main():
    if not BIN.is_file():
        raise RuntimeError(f"Release executable missing: {BIN}")
    with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as sock:
        sock.bind(("127.0.0.1", 0))
        port = sock.getsockname()[1]
    base = f"http://127.0.0.1:{port}"

    def fetch(path, data=None, origin=None, timeout=15):
        headers = {}
        if data is not None:
            headers["Content-Type"] = "application/json"
        if origin is not None:
            headers["Origin"] = origin
        req = Request(base + path, data=None if data is None else json.dumps(data).encode(), headers=headers)
        opener = build_opener(ProxyHandler({}))
        try:
            with opener.open(req, timeout=timeout) as response:
                return response.status, response.headers, response.read()
        except HTTPError as response:
            return response.code, response.headers, response.read()

    def check(path, expected, data=None, origin=None):
        status, headers, body = fetch(path, data, origin)
        assert status == expected, (path, status, body[:500])
        return headers, json.loads(body), body

    def config(resolvers, attempts=2, timeout_ms=1000):
        return {
            "domains": ["example.com"],
            "resolvers": [{"name": name, "endpoint": f"127.0.0.1:{p}"} for name, p in resolvers],
            "qtypes": ["A"],
            "attempts": attempts,
            "timeout_ms": timeout_ms,
            "concurrency": len(resolvers),
            "transport": "auto",
        }

    proc = subprocess.Popen([str(BIN), "serve", "--port", str(port)], cwd=ROOT,
                            stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
    try:
        for _ in range(50):
            if proc.poll() is not None:
                raise RuntimeError("Rusif exited before becoming ready")
            try:
                _, health, _ = check("/api/v1/health", 200)
                break
            except OSError:
                time.sleep(0.1)
        else:
            raise RuntimeError("Health endpoint not ready")
        assert health["stage"] == 5 and health["measurement_enabled"] is True
        assert health["scan_busy"] is False and health["overall_budget_ms"] == 90000
        check("/api/v1/scans/latest", 404)

        with ExitStack() as stack:
            full = stack.enter_context(mock_resolver("full"))
            truncate = stack.enter_context(mock_resolver("truncate"))
            nx = stack.enter_context(mock_resolver("nxdomain"))
            silent = stack.enter_context(mock_resolver("silent"))
            cfg = config([("full", full), ("truncate", truncate), ("nxdomain", nx)])
            headers, first, first_bytes = check("/api/v1/scans", 200, cfg, base)
            assert headers["Cache-Control"] == "no-store"
            assert first["stage"] == 5 and first["run"]["counts"]["completed"] == 6
            summaries = {s["resolver"]["name"]: s for s in first["resolver_summaries"]}
            assert summaries["full"]["address_replies"] == 2
            assert summaries["truncate"]["tcp_fallbacks"] == 2
            assert summaries["nxdomain"]["rcodes"] == {"NXDOMAIN": 2}
            assert summaries["nxdomain"]["address_replies"] == 0
            assert first["comparisons"][0]["status"] == "different"
            headers, downloaded, raw = check(first["report_url"], 200)
            assert downloaded == first and raw == first_bytes
            assert "attachment" in headers["Content-Disposition"]
            assert check("/api/v1/scans/latest", 200)[2] == first_bytes
            print("PASS: actual scan, metrics, TC fallback, NXDOMAIN, exact report download")

            invalid = dict(cfg, attempts=0)
            assert check("/api/v1/scans", 400, invalid, base)[1]["error"]["field"] == "attempts"
            assert check("/api/v1/scans", 403, cfg, "https://foreign.invalid")[1]["error"]["code"] == "forbidden_origin"
            assert check("/api/v1/scans/latest", 200)[2] == first_bytes
            print("PASS: invalid and cross-origin requests do not replace last report")

            silent_cfg = config([("silent", silent)], attempts=1, timeout_ms=2200)
            with ThreadPoolExecutor(max_workers=1) as pool:
                pending = pool.submit(check, "/api/v1/scans", 200, silent_cfg, base)
                for _ in range(50):
                    if check("/api/v1/health", 200)[1]["scan_busy"]:
                        break
                    if pending.done():
                        raise AssertionError("silent request completed before busy test")
                    time.sleep(0.025)
                else:
                    raise AssertionError("scan never reported busy")
                assert check("/api/v1/scans", 409, cfg, base)[1]["error"]["code"] == "scan_busy"
                _, second, _ = pending.result(timeout=10)
            assert second["run"]["status"] == "complete"
            assert second["resolver_summaries"][0]["timeouts"] == 1
            assert second["resolver_summaries"][0]["latency"] is None
            assert check("/api/v1/health", 200)[1]["scan_busy"] is False
            check(first["report_url"], 404)
            assert check("/api/v1/scans/latest", 200)[1] == second
            print("PASS: concurrent request 409, timeout as sample, guard release, old report removed")

            reports = ROOT / "reports"
            reports.mkdir(exist_ok=True)
            # Preserve the actual JSON response; evidence metadata is separate.
            (reports / "stage5_api_multi_mock.json").write_bytes(first_bytes + b"\n")
            (reports / "stage5_api_timeout_mock.json").write_text(json.dumps(second, indent=2) + "\n")
            (reports / "stage5_api_evidence.json").write_text(json.dumps({
                "evidence_type": "actual_rust_http_server_loopback_dns_fixture",
                "multi_report_id": first["report_id"], "timeout_report_id": second["report_id"],
                "external_dns": False,
            }, indent=2) + "\n")
    finally:
        if proc.poll() is None:
            proc.terminate()
        try:
            logs = proc.communicate(timeout=5)[0]
        except subprocess.TimeoutExpired:
            proc.kill()
            logs = proc.communicate()[0]
        print(logs.strip())
    print("SCAN API SMOKE: PASS (production Rust server, loopback DNS fixtures)")


if __name__ == "__main__":
    main()
