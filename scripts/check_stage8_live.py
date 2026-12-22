#!/usr/bin/env python3
"""Stage 8 QA of the production Rust binary; all DNS is loopback-only."""
from argparse import ArgumentParser
from concurrent.futures import ThreadPoolExecutor
from contextlib import contextmanager, ExitStack
from datetime import datetime, timezone
from http.client import HTTPConnection
import json
from pathlib import Path
import socket
import subprocess
import sys
import time

sys.dont_write_bytecode = True
from mock_dns_server import mock_resolver

ROOT = Path(__file__).resolve().parents[1]
REPORTS = ROOT / "reports"
BIN = ROOT / "target" / "release" / "rusif"
HEALTH = "/api/v1/health"
PLANS = "/api/v1/plans"
SCANS = "/api/v1/scans"
LATEST = SCANS + "/latest"


class Client:
    def __init__(self, port):
        self.port = port
        self.url = f"http://127.0.0.1:{port}"

    def request(self, method, path, body=None, headers=None):
        headers = dict(headers or {})
        if isinstance(body, dict):
            body = json.dumps(body).encode()
            headers.setdefault("Content-Type", "application/json")
        connection = HTTPConnection("127.0.0.1", self.port, timeout=20)
        try:
            connection.request(method, path, body=body, headers=headers)
            response = connection.getresponse()
            return response.status, dict((key.lower(), value) for key, value in response.getheaders()), response.read()
        finally:
            connection.close()

    def json(self, path, data=None):
        status, _, raw = self.request("POST" if data is not None else "GET", path, data)
        assert status == 200, (path, status, raw[:500])
        return json.loads(raw)


@contextmanager
def rust_server():
    if not BIN.is_file():
        raise RuntimeError("Build the production release first: cargo build --locked --release --target-dir target")
    # Obtain an independent ephemeral port, with retry on startup collisions.
    for attempt in range(3):
        with socket.socket() as sock:
            sock.bind(("127.0.0.1", 0))
            port = sock.getsockname()[1]
        client = Client(port)
        log_path = REPORTS / "stage8_server.log"
        with log_path.open("a", encoding="utf-8") as log:
            process = subprocess.Popen(
                [str(BIN), "serve", "--port", str(port)], cwd=ROOT,
                stdout=log, stderr=subprocess.STDOUT,
            )
            ready = False
            try:
                for _ in range(80):
                    if process.poll() is not None:
                        break
                    try:
                        health = client.json(HEALTH)
                        ready = health["name"] == "Rusif" and health["mode"] == "local"
                        if ready and process.poll() is None:
                            break
                    except (OSError, AssertionError, ValueError, KeyError):
                        pass
                    time.sleep(0.1)
                if ready and process.poll() is None:
                    yield client
                    return
            finally:
                if process.poll() is None:
                    process.terminate()
                    try:
                        process.wait(timeout=5)
                    except subprocess.TimeoutExpired:
                        process.kill()
                        process.wait()
    raise RuntimeError("Could not start release binary; inspect reports/stage8_server.log")


def config(port, name="local", **changes):
    return {
        "domains": ["example.com"], "resolvers": [{"name": name, "endpoint": f"127.0.0.1:{port}"}],
        "qtypes": ["A"], "attempts": 1, "timeout_ms": 1000,
        "concurrency": 1, "transport": "udp", **changes,
    }


def check_error(result, status, code, field=None):
    actual, headers, raw = result
    assert actual == status, (status, actual, raw[:500])
    assert headers["content-type"].startswith("application/json"), headers
    error = json.loads(raw)["error"]
    assert error["code"] == code, error
    assert isinstance(error["message"], str) and error["message"], error
    if field is not None:
        assert error["field"] == field, error
    return {"http_status": actual, "error_code": code, "field": error.get("field")}


def evidence(filename, data):
    record = {
        "timestamp_utc": datetime.now(timezone.utc).isoformat(),
        "scope": "actual Rust release; loopback-only DNS fixtures",
        "source_head": subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT, text=True).strip(),
        "result": "PASS", **data,
    }
    (REPORTS / filename).write_text(json.dumps(record, indent=2) + "\n", encoding="utf-8")


def http_checks(client):
    from check_stage7_live import verify_csv
    results = {}
    health = client.json(HEALTH)
    assert health["status"] == "ready" and health["scan_busy"] is False
    assert health["version"] == "0.1.0" and health["analytics_version"] == 1
    assert health["overall_budget_ms"] == 90000 and health["csv_enabled"] is True
    for path, asset, mime in [
        ("/", "index.html", "text/html"),
        ("/assets/app.css", "app.css", "text/css"),
        ("/assets/app.js", "app.js", "text/javascript"),
    ]:
        status, headers, raw = client.request("GET", path)
        assert status == 200 and headers["content-type"].startswith(mime), (path, status, headers)
        assert raw == (ROOT / "web" / asset).read_bytes(), f"stale embedded asset: {asset}"
        assert headers["cache-control"] == "no-store"
        assert headers["x-content-type-options"] == "nosniff"
        assert headers["referrer-policy"] == "no-referrer"
        csp = headers["content-security-policy"]
        assert "script-src 'self'" in csp and "frame-ancestors 'none'" in csp
    results["embedded_assets_and_headers"] = "PASS"
    results["fresh_report_404"] = check_error(client.request("GET", LATEST), 404, "report_not_found")
    results["unknown_route_404"] = check_error(client.request("GET", "/api/v1/missing"), 404, "not_found")
    assert client.request("GET", PLANS)[0] == 405
    print("PASS: fresh server, exact embedded assets, response headers, 404 and 405")

    # A listening UDP socket detects any unintended DNS datagrams during
    # dry-run and rejected requests, without emitting a response.
    with ExitStack() as stack:
        probe = stack.enter_context(socket.socket(socket.AF_INET, socket.SOCK_DGRAM))
        probe.bind(("127.0.0.1", 0))
        probe_port = probe.getsockname()[1]
        other_port = stack.enter_context(mock_resolver("full"))
        cfg = config(probe_port)
        dedup = client.json(PLANS, {**cfg, "domains": ["Example.COM", "example.com."], "qtypes": ["A", "A"]})
        assert dedup["dry_run"] is True and dedup["planned_attempts"] == 1
        assert dedup["domains"] == ["example.com."] and dedup["qtypes"] == ["A"]
        limit = {**cfg, "domains": [f"d{i}.example.com" for i in range(10)], "qtypes": ["A", "AAAA"], "attempts": 10}
        assert client.json(PLANS, limit)["planned_attempts"] == 200
        extra = {"name": "other", "endpoint": f"127.0.0.1:{other_port}"}
        invalid = [
            ("empty_domains", {**cfg, "domains": []}, "domains"),
            ("invalid_hostname", {**cfg, "domains": ["https://example.com"]}, "domains"),
            ("duplicate_resolver", {**cfg, "resolvers": cfg["resolvers"] * 2}, "resolvers"),
            ("endpoint_port_zero", {**cfg, "resolvers": [{"name": "local", "endpoint": "127.0.0.1:0"}]}, "resolvers"),
            ("empty_qtypes", {**cfg, "qtypes": []}, "qtypes"),
            ("attempts_zero", {**cfg, "attempts": 0}, "attempts"),
            ("timeout_over_limit", {**cfg, "timeout_ms": 5001}, "timeout_ms"),
            ("concurrency_over_limit", {**cfg, "concurrency": 9}, "concurrency"),
            ("workload_400", {**limit, "resolvers": limit["resolvers"] + [extra]}, "workload"),
        ]
        for name, payload, field in invalid:
            for route in (PLANS, SCANS):
                results[f"{name}_{route.rsplit('/', 1)[1]}"] = check_error(
                    client.request("POST", route, payload), 400, "invalid_config", field
                )
        results["malformed_json"] = check_error(
            client.request("POST", SCANS, b"{", {"Content-Type": "application/json"}), 400, "invalid_json"
        )
        results["unsupported_content_type"] = check_error(
            client.request("POST", SCANS, b"{}", {"Content-Type": "text/plain"}), 415, "invalid_json"
        )
        results["large_body"] = check_error(
            client.request("POST", SCANS, b'"' + b"x" * 17000 + b'"', {"Content-Type": "application/json"}),
            413, "invalid_json"
        )
        results["foreign_host"] = check_error(
            client.request("POST", SCANS, cfg, {"Host": "foreign.invalid"}), 403, "forbidden_host"
        )
        results["foreign_origin"] = check_error(
            client.request("POST", SCANS, cfg, {"Origin": "https://foreign.invalid"}), 403, "forbidden_origin"
        )
        check_error(client.request("GET", LATEST), 404, "report_not_found")
        probe.settimeout(0.25)
        try:
            probe.recvfrom(512)
        except socket.timeout:
            pass
        else:
            raise AssertionError("A rejected request or dry-run emitted DNS traffic")
    results["dry_run_boundary_and_no_udp"] = {"limit_accepted": 200, "rejected_job_count": 400, "udp_received": False}
    print("PASS: 200-job limit, invalid requests, 400/403/413/415, dry-run no UDP packets")

    with mock_resolver("full") as full, mock_resolver("silent") as silent:
        good = config(full)
        first = client.json(SCANS, good)
        assert first["analytics"]["overall"]["valid_replies"] == 1
        assert client.json(LATEST) == first

        # Poll server admission while a real, bounded silent scan is active.
        # Four sequential 1s deadlines allow ample time for the competing request.
        slow = config(silent, name="silent", attempts=4)
        with ThreadPoolExecutor(max_workers=1) as executor:
            future = executor.submit(client.json, SCANS, slow)
            deadline = time.monotonic() + 5
            while time.monotonic() < deadline and not future.done():
                if client.json(HEALTH)["scan_busy"]:
                    break
                time.sleep(0.025)
            else:
                raise AssertionError("Did not observe scan_busy during silent scan")
            results["busy_409"] = check_error(client.request("POST", SCANS, good), 409, "scan_busy")
            assert client.json(LATEST) == first, "old report lost while running"
            timeout_report = future.result(timeout=20)
        assert client.json(HEALTH)["scan_busy"] is False
        a = timeout_report["analytics"]["overall"]
        assert a["planned"] == a["completed"] == a["outcomes"]["timeout"] == 4
        assert a["valid_replies"] == 0 and a["latency"] is None and a["timeout_rate_pct"] == 100.0
        assert timeout_report["run"]["status"] == "complete"
        status, headers, raw = client.request("GET", timeout_report["csv_url"])
        assert status == 200 and headers["content-type"].startswith("text/csv")
        rows = verify_csv(timeout_report, raw)
        assert all(row["reply_latency_ms"] == "" and row["outcome"] == "timeout" for row in rows)
        restored = client.json(SCANS, good)
        assert restored["analytics"]["overall"]["valid_replies"] == 1
        assert client.json(LATEST) == restored
        for path in (timeout_report["csv_url"], timeout_report["report_url"], first["csv_url"]):
            check_error(client.request("GET", path), 404, "report_not_found")
        results["timeout_and_recovery"] = {
            "completed": 4, "valid_replies": 0, "direct_timeouts": 4,
            "timeout_rate_pct": 100, "latency": None, "recovered_valid_replies": 1,
        }
    print("PASS: 409 admission, report retention, timeout/N/A, CSV, recovery and stale IDs")
    evidence("stage8_http_evidence.json", {"checks": results, "health": health})


def keyboard_to(page, selector):
    target = page.locator(selector)
    for _ in range(100):
        if target.evaluate("(el) => el === document.activeElement"):
            return
        page.keyboard.press("Tab")
    raise AssertionError(f"Target unreachable via Tab: {selector}")


def keyboard_activate(page, selector):
    keyboard_to(page, selector)
    page.keyboard.press("Enter")


def browser_checks(client):
    from playwright.sync_api import expect, sync_playwright
    from check_ui_mock import launch_args

    with mock_resolver("full") as full, mock_resolver("silent") as silent, sync_playwright() as p:
        browser = p.chromium.launch(**launch_args(p))
        try:
            page = browser.new_page(viewport={"width": 1440, "height": 1000}, accept_downloads=True)
            failures, traffic = [], []
            page.on("pageerror", lambda error: failures.append(str(error)))
            page.on("request", lambda request: traffic.append((request.method, request.url)))
            page.goto(client.url)
            expect(page.locator("#run-button")).to_be_enabled()
            page.keyboard.press("Tab")
            expect(page.locator("#skip-link")).to_be_focused()
            page.keyboard.press("Enter")
            expect(page.locator("#main-content")).to_be_focused()
            keyboard_activate(page, '[data-nav="about"]')
            expect(page.locator("#about-view")).to_be_visible()
            expect(page.locator('[data-nav="about"]')).to_have_attribute("aria-current", "page")
            keyboard_activate(page, '[data-nav="scan"]')
            expect(page.locator("#scan-view")).to_be_visible()

            # Set loopback-only inputs before activating any scan.
            for preset in page.locator('input[name="resolver"]').all():
                preset.uncheck()
            page.locator("#custom-enabled").check()
            page.locator("#custom-name").fill("silent")
            page.locator("#custom-endpoint").fill(f"127.0.0.1:{silent}")
            page.locator("#attempts").fill("1")
            keyboard_to(page, ".advanced summary")
            page.keyboard.press("Space")
            expect(page.locator("#timeout")).to_be_visible()
            page.locator("#timeout").fill("1000")
            page.locator("#transport").select_option("udp")
            page.locator("#domains").fill("https://example.com")
            keyboard_activate(page, "#validate-button")
            expect(page.locator("#form-message")).to_contain_text("ERROR")
            expect(page.locator("#validate-button")).to_be_enabled()

            page.locator("#domains").fill("example.com")
            keyboard_activate(page, "#validate-button")
            expect(page.locator("#plan-attempts")).to_have_text("1")
            expect(page.locator("#download-plan")).to_be_enabled()
            with page.expect_download() as dl:
                keyboard_activate(page, "#download-plan")
            assert json.loads(Path(dl.value.path()).read_text())["planned_attempts"] == 1
            assert not any(m == "POST" and u.endswith(SCANS) for m, u in traffic)
            page.screenshot(path=str(REPORTS / "stage8_configuration.png"), full_page=True)
            print("PASS: keyboard navigation, invalid form recovery, plan download and no scan on validation")

            keyboard_activate(page, "#run-button")
            expect(page.locator("#results-heading")).to_be_focused(timeout=15000)
            expect(page.locator("#metric-replies")).to_have_text("0")
            expect(page.locator("#latency-bars")).to_contain_text("N/A")
            expect(page.locator("#report-notice")).to_contain_text("no valid DNS replies")
            expect(page.locator("#analytic-timeout-rate")).to_have_text("100.0%")
            expect(page.locator("#download-csv")).to_be_enabled()
            with page.expect_download() as dl:
                keyboard_activate(page, "#download-csv")
            stored = client.json(LATEST)
            assert Path(dl.value.path()).read_bytes() == client.request("GET", stored["csv_url"])[2]
            page.screenshot(path=str(REPORTS / "stage8_timeout.png"), full_page=True)

            keyboard_activate(page, '[data-nav="scan"]')
            page.locator("#custom-name").fill("full")
            page.locator("#custom-endpoint").fill(f"127.0.0.1:{full}")
            page.locator("#custom-enabled-2").check()
            page.locator("#custom-name-2").fill("silent")
            page.locator("#custom-endpoint-2").fill(f"127.0.0.1:{silent}")
            expect(page.locator("#run-button")).to_be_enabled()
            keyboard_activate(page, "#run-button")
            expect(page.locator("#results-heading")).to_be_focused(timeout=15000)
            expect(page.locator("#metric-replies")).to_have_text("1")
            expect(page.locator("#metric-completed")).to_have_text("2")
            expect(page.locator("#analytic-timeout-rate")).to_have_text("50.0%")
            expect(page.locator("#report-notice")).to_be_hidden()
            page.locator("#outcome-filter").select_option("timeout")
            expect(page.locator("#sample-count")).to_contain_text("Showing 1 of 2")
            page.locator("#outcome-filter").select_option("")
            assert sum(m == "POST" and u.endswith(SCANS) for m, u in traffic) == 2
            print("PASS: keyboard scan and export, all-timeout state and mixed-result recovery")

            report = client.json(LATEST)
            sizes = []
            for width, height in [(1440, 1000), (768, 1024), (390, 844)]:
                page.set_viewport_size({"width": width, "height": height})
                for view in ("scan", "results", "about"):
                    keyboard_activate(page, f'[data-nav="{view}"]')
                    expect(page.locator(f"#{view}-view")).to_be_visible()
                    assert page.evaluate("document.documentElement.scrollWidth <= window.innerWidth"), (width, view)
                sizes.append(width)
                keyboard_activate(page, '[data-nav="results"]')
                expect(page.locator("#report-identity")).to_contain_text(report["report_id"])
                page.screenshot(path=str(REPORTS / f"stage8_results_{width}.png"), full_page=True)
            table_selector = '[aria-label="Raw DNS sample table"]'
            table = page.locator(table_selector)
            assert table.evaluate("(el) => el.scrollWidth > el.clientWidth")
            keyboard_to(page, table_selector)
            expect(table).to_be_focused()
            assert table.evaluate("(el) => getComputedStyle(el).outlineStyle !== 'none' && parseFloat(getComputedStyle(el).outlineWidth) > 0")
            page.keyboard.press("ArrowRight")
            page.wait_for_function("(s) => document.querySelector(s).scrollLeft > 0", arg=table_selector)
            print("PASS: 1440/768/390px layouts, keyboard-reachable table and horizontal scroll")

            # Simulate a browser transport failure for the health request only.
            offline = browser.new_page()
            offline.on("pageerror", lambda error: failures.append(str(error)))
            offline.route("**/api/v1/health", lambda route: route.abort())
            offline.goto(client.url)
            expect(offline.locator("#runtime-status")).to_have_text("BACKEND OFFLINE")
            expect(offline.locator("#run-button")).to_be_disabled()
            offline.unroute("**/api/v1/health")
            keyboard_activate(offline, "#refresh-health")
            expect(offline.locator("#run-button")).to_be_enabled()
            keyboard_activate(offline, '[data-nav="results"]')
            expect(offline.locator("#report-identity")).to_contain_text(report["report_id"])
            assert not failures, failures
            print("PASS: browser offline/reconnect, retained report and no uncaught page errors")
            evidence("stage8_browser_evidence.json", {
                "viewports_px": sizes, "keyboard_plan_and_scan": True,
                "scan_requests": 2, "timeout_recovery": True, "offline_recovery": True,
                "report_id": report["report_id"], "page_errors": failures,
            })
        finally:
            browser.close()


def main():
    parser = ArgumentParser(description=__doc__)
    parser.add_argument("suite", choices=["http", "browser"])
    args = parser.parse_args()
    REPORTS.mkdir(exist_ok=True)
    (REPORTS / f"stage8_{args.suite}_evidence.json").unlink(missing_ok=True)
    with rust_server() as client:
        if args.suite == "http":
            http_checks(client)
        else:
            browser_checks(client)
    print(f"STAGE 8 {args.suite.upper()}: PASS")


if __name__ == "__main__":
    main()
