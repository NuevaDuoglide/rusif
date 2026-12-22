#!/usr/bin/env python3
"""Smoke-test the actual built Rust executable on local loopback only."""
import json
import socket
import subprocess
import sys
import time
from pathlib import Path
from urllib.error import HTTPError
from urllib.request import ProxyHandler, Request, build_opener

ROOT = Path(__file__).resolve().parents[1]
BIN = ROOT / "target" / "release" / ("rusif.exe" if sys.platform == "win32" else "rusif")


def main():
    if not BIN.is_file():
        raise RuntimeError(f"Release executable missing: {BIN}")
    with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as sock:
        sock.bind(("127.0.0.1", 0))
        port = sock.getsockname()[1]
    base = f"http://127.0.0.1:{port}"
    opener = build_opener(ProxyHandler({}))
    proc = subprocess.Popen([str(BIN), "serve", "--port", str(port)], cwd=ROOT, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
    try:
        def fetch(path, method="GET", data=None, headers=None):
            request = Request(base + path, method=method, data=data, headers=headers or {})
            try:
                with opener.open(request, timeout=2) as response:
                    return response.status, response.headers, response.read()
            except HTTPError as response:
                return response.code, response.headers, response.read()

        for _ in range(30):
            if proc.poll() is not None:
                raise RuntimeError("Rusif exited before becoming ready")
            try:
                status, _, body = fetch("/api/v1/health")
                if status == 200:
                    break
            except OSError:
                pass
            time.sleep(0.15)
        else:
            raise RuntimeError("health endpoint not ready")
        health = json.loads(body)
        assert health["stage"] == 5 and health["measurement_enabled"] is True and health["scan_busy"] is False
        print("PASS: live Rust health endpoint")

        for path, expected in [("/", "text/html"), ("/assets/app.css", "text/css"), ("/assets/app.js", "text/javascript")]:
            status, headers, body = fetch(path)
            assert status == 200 and headers["Content-Type"].startswith(expected) and body
            assert "Content-Security-Policy" in headers
        print("PASS: embedded web assets and CSP")

        config = (ROOT / "examples" / "scan.json").read_bytes()
        headers = {"Content-Type": "application/json", "Origin": base}
        status, _, body = fetch("/api/v1/plans", "POST", config, headers)
        plan = json.loads(body)
        assert status == 200 and plan["planned_attempts"] == 30 and plan["dry_run"] is True
        print("PASS: real API scan-plan validation")

        invalid = json.loads(config)
        invalid["attempts"] = 0
        status, _, body = fetch("/api/v1/plans", "POST", json.dumps(invalid).encode(), headers)
        assert status == 400 and json.loads(body)["error"]["field"] == "attempts"
        print("PASS: invalid configuration rejected")

        status, _, body = fetch("/api/v1/plans", "POST", config, {"Content-Type": "application/json", "Origin": "https://invalid.example"})
        assert status == 403 and json.loads(body)["error"]["code"] == "forbidden_origin"
        status, _, body = fetch("/api/v1/scans", "POST", b"{}", headers)
        assert status == 400 and json.loads(body)["error"]["code"] == "invalid_json"
        print("PASS: cross-origin rejection and malformed scan request rejected without DNS")
    finally:
        if proc.poll() is None:
            proc.terminate()
        try:
            logs = proc.communicate(timeout=4)[0]
        except subprocess.TimeoutExpired:
            proc.kill()
            logs = proc.communicate()[0]
        print(logs.strip())
    print("HTTP SMOKE TEST: PASS (real Rust server, no DNS probes)")


if __name__ == "__main__":
    main()
