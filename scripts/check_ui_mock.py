#!/usr/bin/env python3
"""Rendered Stage 6 browser tests against a deterministic mock HTTP API.
No DNS queries and no Rust runtime. Reports/screenshots are fixture-only.
"""
from contextlib import contextmanager
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import shutil
import sys
import threading
import time
import uuid

from playwright.sync_api import expect, sync_playwright

ROOT = Path(__file__).resolve().parents[1]
REPORTS = ROOT / "reports"
CSP = "default-src 'self'; script-src 'self'; style-src 'self'; connect-src 'self'; object-src 'none'; base-uri 'none'; frame-ancestors 'none'; form-action 'self'"


def launch_args(p):
    args = {"headless": True, "args": ["--no-sandbox"]}
    executable = os.environ.get("CHROMIUM_PATH")
    if not executable and not Path(p.chromium.executable_path).is_file():
        executable = shutil.which("chromium") or shutil.which("chromium-browser")
    if executable:
        args["executable_path"] = executable
    return args


def normalized(cfg):
    return {**cfg, "domains": list(dict.fromkeys(d.strip().lower().rstrip(".") + "." for d in cfg["domains"] if d.strip())),
            "qtypes": list(dict.fromkeys(cfg["qtypes"]))}


def plan(cfg):
    cfg = normalized(cfg)
    return {**cfg, "stage": 1, "dry_run": True,
            "planned_attempts": len(cfg["domains"]) * len(cfg["resolvers"]) * len(cfg["qtypes"]) * cfg["attempts"],
            "overall_budget_ms": 90000}


def make_report(cfg, scenario):
    cfg = normalized(cfg)
    planned = plan(cfg)["planned_attempts"]
    partial = scenario == "partial"
    samples = []
    for attempt in range(1, cfg["attempts"] + 1):
        for domain in cfg["domains"]:
            for qtype in cfg["qtypes"]:
                for i, resolver in enumerate(cfg["resolvers"]):
                    seq = len(samples) + 1
                    status = "completed"
                    if partial and seq == planned:
                        status = "budget_cancelled"
                    elif partial and seq == planned - 1:
                        status = "not_started"
                    transport = None
                    if status == "completed":
                        silent = scenario == "timeout"
                        negative = i % 2 == 1 and not silent
                        addresses = [] if silent or negative else ["192.0.2.10" if qtype == "A" else "2001:db8::10"]
                        latency = cfg["timeout_ms"] if silent else 12.0 + i * 7.0
                        transport = {"outcome": "timeout" if silent else "response", "elapsed_ms": latency,
                                     "initial_transport": "udp", "final_transport": "udp", "tcp_fallback": False,
                                     "response": None if silent else {"rcode": 3 if negative else 0, "rcode_name": "NXDOMAIN" if negative else "NOERROR", "observed_addresses": addresses},
                                     "failure": {"kind":"timeout","message":"Fixture timeout"} if silent else None}
                    samples.append({"sequence": seq, "job": {"domain": domain, "resolver": resolver, "qtype": qtype, "attempt": attempt},
                                    "status": status, "attempt": transport, "error": None if status == "completed" else "Fixture overall budget expired"})
    summaries = []
    for resolver in cfg["resolvers"]:
        subset = [s for s in samples if s["job"]["resolver"] == resolver]
        complete = [s for s in subset if s["status"] == "completed"]
        replies = [s for s in complete if s["attempt"]["outcome"] == "response"]
        lat = [s["attempt"]["elapsed_ms"] for s in replies]
        summaries.append({"resolver": resolver, "planned": len(subset), "completed": len(complete),
                          "valid_replies": len(replies), "address_replies": sum(bool(s["attempt"]["response"]["observed_addresses"]) for s in replies),
                          "timeouts": len(complete)-len(replies), "fallback_timeouts":0, "tcp_fallbacks":0,
                          "reply_rate_pct": 100.0 * len(replies)/len(complete) if complete else None,
                          "latency": {"p50_ms":lat[0], "p95_ms":lat[0], "sample_size":len(lat)} if lat else None})
    comparisons = []
    for domain in cfg["domains"]:
        for qtype in cfg["qtypes"]:
            obs = []
            for resolver in cfg["resolvers"]:
                replies = [s["attempt"]["response"] for s in samples if s["job"]["resolver"] == resolver and s["job"]["domain"] == domain and s["job"]["qtype"] == qtype and s["attempt"] and s["attempt"]["response"]]
                signatures = [{"rcode":replies[0]["rcode"],"addresses":replies[0]["observed_addresses"]}] if replies else []
                obs.append({"resolver":resolver,"complete_replies":len(replies),"signatures":signatures})
            comparable = sum(bool(o["signatures"]) for o in obs)
            all_sigs = {json.dumps(o["signatures"],sort_keys=True) for o in obs if o["signatures"]}
            comparisons.append({"domain":domain,"qtype":qtype,"status":"insufficient_data" if comparable<2 else ("consistent" if len(all_sigs)==1 else "different"),
                                "comparable_resolvers":comparable,"planned_resolvers":len(obs),"resolvers":obs})
    counts = {"planned":planned,"completed":sum(s["status"]=="completed" for s in samples),
              "budget_cancelled":sum(s["status"]=="budget_cancelled" for s in samples),
              "not_started":sum(s["status"]=="not_started" for s in samples),"engine_errors":0}
    counts["started"] = counts["completed"] + counts["budget_cancelled"]
    rid = uuid.uuid4().hex
    return {"stage":5,"schema_version":1,"report_id":rid,"report_url":f"/api/v1/scans/{rid}/report.json",
            "run":{"stage":4,"schema_version":1,"measurement_vantage_point":"browser_mock_fixture","started_at_unix_ms":1760000000000,
                   "elapsed_ms":260.0,"budget_ms":90000,"status":"complete" if counts["completed"]==planned else "partial","counts":counts,
                   "plan":plan(cfg),"samples":samples},"resolver_summaries":summaries,"comparisons":comparisons}


class Fixture(BaseHTTPRequestHandler):
    def log_message(self, *_args):
        pass

    def send_payload(self, status, mime, data):
        self.send_response(status)
        self.send_header("Content-Type", mime)
        self.send_header("Content-Length", str(len(data)))
        self.send_header("Content-Security-Policy", CSP)
        self.send_header("Cache-Control", "no-store")
        self.end_headers()
        try:
            self.wfile.write(data)
        except (BrokenPipeError, ConnectionResetError):
            pass

    def send_json(self, status, value):
        self.send_payload(status, "application/json", json.dumps(value).encode())

    def do_GET(self):
        paths = {"/":("index.html","text/html; charset=utf-8"),
                 "/assets/app.css":("app.css","text/css"),
                 "/assets/app.js":("app.js","text/javascript")}
        if self.path in paths:
            name, mime = paths[self.path]
            self.send_payload(200, mime, (ROOT/"web"/name).read_bytes())
        elif self.path == "/api/v1/health":
            self.send_json(200, {"name":"Rusif","stage":5,"version":"0.1.0","status":"ready","mode":"local",
                                 "measurement_enabled":True,"scan_busy":self.server.busy,"overall_budget_ms":90000})
        elif self.path == "/api/v1/scans/latest" and self.server.latest:
            self.send_json(200,self.server.latest)
        else:
            self.send_json(404, {"error":{"code":"report_not_found","message":"No report retained"}})

    def do_POST(self):
        cfg=json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        if any("://" in d for d in cfg["domains"]):
            self.send_json(400,{"error":{"code":"invalid_config","field":"domains","message":"Invalid DNS hostname"}})
            return
        if self.path == "/api/v1/plans":
            self.send_json(200,plan(cfg))
            return
        if self.path != "/api/v1/scans":
            self.send_json(404,{"error":{"message":"Not found"}})
            return
        self.server.scan_calls += 1
        scenario = self.server.scenario
        if scenario=="busy":
            self.send_json(409,{"error":{"code":"scan_busy","message":"Another scan is running."}})
            return
        self.server.busy=True
        try:
            time.sleep(1.5)
            if scenario=="malformed":
                result = {"stage":5}
            else:
                self.server.latest = make_report(cfg,scenario)
                result = self.server.latest
        finally:
            self.server.busy=False
        self.send_json(200,result)


@contextmanager
def mock_server():
    server=ThreadingHTTPServer(("127.0.0.1",0),Fixture)
    server.latest=None
    server.busy=False
    server.scenario="complete"
    server.scan_calls=0
    thread=threading.Thread(target=server.serve_forever,daemon=True)
    thread.start()
    try:
        yield server, f"http://127.0.0.1:{server.server_port}"
    finally:
        server.shutdown()
        server.server_close()
        thread.join(timeout=3)


def main():
    REPORTS.mkdir(exist_ok=True)
    with mock_server() as (server, url), sync_playwright() as p:
        browser=p.chromium.launch(**launch_args(p))
        page=browser.new_page(viewport={"width":1440,"height":1000},accept_downloads=True)
        errors=[]
        page.on("pageerror",lambda error: errors.append(str(error)))
        page.goto(url)
        expect(page.locator("#runtime-status")).to_have_text("LOCAL / READY")
        expect(page.locator("#run-button")).to_be_enabled()
        expect(page.locator("#planned-count")).to_have_text("30")
        assert server.scan_calls == 0
        page.keyboard.press("Tab")
        expect(page.locator("#skip-link")).to_be_focused()
        page.keyboard.press("Enter")
        expect(page.locator("#main-content")).to_be_focused()
        page.screenshot(path=str(REPORTS/"stage6_mock_scan_desktop.png"),full_page=True)
        page.locator('input[name="qtype"][value="AAAA"]').check()
        expect(page.locator("#planned-count")).to_have_text("60")
        page.locator("#custom-enabled").check()
        page.locator("#custom-endpoint").fill("127.0.0.1:53535")
        page.locator("#custom-enabled-2").check()
        page.locator("#custom-endpoint-2").fill("127.0.0.1:53536")
        expect(page.locator("#planned-count")).to_have_text("120")
        page.locator("#custom-enabled").uncheck()
        page.locator("#custom-enabled-2").uncheck()
        page.get_by_text("Advanced settings",exact=True).click()
        expect(page.locator("#timeout")).to_be_visible()
        page.get_by_role("button",name="Validate plan").click()
        expect(page.locator("#plan-panel")).to_be_visible()
        expect(page.locator("#plan-attempts")).to_have_text("60")
        assert server.scan_calls == 0
        with page.expect_download() as dl:
            page.get_by_role("button",name="Download plan JSON").click()
        assert json.loads(Path(dl.value.path()).read_text())["dry_run"]
        print("PASS: real browser defaults, custom resolvers, advanced settings, dry run and export")

        page.locator("#domains").fill("https://example.com")
        page.get_by_role("button",name="Validate plan").click()
        expect(page.locator("#form-message")).to_contain_text("Invalid DNS hostname")
        page.get_by_role("button",name="Restore examples").click()
        page.locator("#domains").fill("\n".join("host"+str(i)+".example" for i in range(10)))
        page.locator("#attempts").fill("10")
        expect(page.locator("#planned-count")).to_have_text("400")
        expect(page.locator("#run-button")).to_be_disabled()
        page.locator("#domains").fill("example.com\nitb.ac.id")
        page.locator("#attempts").fill("2")
        expect(page.locator("#run-button")).to_be_enabled()
        page.get_by_role("button",name="Run scan",exact=True).click()
        expect(page.locator("#activity-panel")).to_be_visible()
        expect(page.locator("#run-button")).to_be_disabled()
        expect(page.locator("#domains")).to_be_disabled()
        expect(page.locator("#report-panel")).to_be_visible()
        expect(page.locator("#metric-planned")).to_have_text("16")
        expect(page.locator("#metric-replies")).to_have_text("16")
        expect(page.locator("#resolver-rows tr")).to_have_count(2)
        expect(page.locator("#comparison-rows tr")).to_have_count(4)
        expect(page.locator("#sample-rows tr")).to_have_count(16)
        expect(page.locator("#results-subtitle")).to_contain_text("browser_mock_fixture")
        expect(page.locator("#report-status")).to_have_text("Complete scan")
        page.screenshot(path=str(REPORTS/"stage6_mock_results_desktop.png"),full_page=True)
        page.locator("#resolver-filter").select_option("google")
        expect(page.locator("#sample-count")).to_have_text("Showing 8 of 16 planned samples.")
        with page.expect_download() as dl:
            page.get_by_role("button",name="Download JSON",exact=True).click()
        assert json.loads(Path(dl.value.path()).read_text()) == server.latest
        print("PASS: run state, complete result, table, chart, filter, actual browser JSON download")

        server.scenario="partial"
        page.get_by_role("link",name="New scan",exact=True).click()
        page.get_by_role("button",name="Run scan",exact=True).click()
        expect(page.locator("#report-status")).to_have_text("Partial scan")
        expect(page.locator("#metric-incomplete")).to_have_text("2")
        expect(page.locator("#report-notice")).to_contain_text("not DNS timeouts")
        page.locator("#outcome-filter").select_option("not_started")
        expect(page.locator("#sample-count")).to_have_text("Showing 1 of 16 planned samples.")
        print("PASS: partial report preserves not-started and cancelled jobs")
        partial_id = server.latest["report_id"]

        server.scenario="malformed"
        page.get_by_role("link",name="New scan",exact=True).click()
        page.get_by_role("button",name="Run scan",exact=True).click()
        expect(page.locator("#activity-message")).to_contain_text("Unexpected scan report")
        expect(page.locator("#run-button")).to_be_enabled()
        page.get_by_role("link",name="Results",exact=True).click()
        expect(page.locator("#report-identity")).to_contain_text(partial_id)
        server.scenario="busy"
        page.get_by_role("link",name="New scan",exact=True).click()
        page.get_by_role("button",name="Run scan",exact=True).click()
        expect(page.locator("#activity-message")).to_contain_text("Another scan")
        expect(page.locator("#run-button")).to_be_enabled()
        print("PASS: invalid report and 409 do not erase old report")

        server.scenario="timeout"
        page.get_by_role("button",name="Run scan",exact=True).click()
        expect(page.locator("#report-notice")).to_contain_text("no valid DNS replies")
        expect(page.locator("#metric-replies")).to_have_text("0")
        expect(page.locator("#latency-bars")).to_contain_text("N/A · n=0")
        expect(page.locator("#comparison-rows")).to_contain_text("Insufficient data")
        page.reload()
        expect(page.locator("#report-panel")).to_be_visible()
        expect(page.locator("#metric-replies")).to_have_text("0")
        print("PASS: timeout/N/A and latest-report recovery on reload")

        mobile=browser.new_page(viewport={"width":390,"height":844},is_mobile=True,has_touch=True)
        mobile.goto(url)
        expect(mobile.locator("#run-button")).to_be_enabled()
        assert mobile.evaluate("document.documentElement.scrollWidth <= window.innerWidth")
        mobile.get_by_role("link",name="Results",exact=True).click()
        expect(mobile.locator("#report-panel")).to_be_visible()
        assert mobile.evaluate("document.documentElement.scrollWidth <= window.innerWidth")
        mobile.screenshot(path=str(REPORTS/"stage6_mock_results_mobile.png"),full_page=True)
        print("PASS: narrow viewport and horizontally contained tables")

        offline=browser.new_page()
        offline.route("**/api/v1/health",lambda route:route.abort())
        offline.goto(url)
        expect(offline.locator("#runtime-status")).to_have_text("BACKEND OFFLINE")
        expect(offline.locator("#run-button")).to_be_disabled()
        offline.unroute("**/api/v1/health")
        offline.get_by_role("button",name="Check connection").click()
        expect(offline.locator("#runtime-status")).to_have_text("LOCAL / READY")
        expect(offline.locator("#run-button")).to_be_enabled()
        print("PASS: offline handling and reconnect")
        assert not errors,errors
        browser.close()
    print("UI MOCK BROWSER: PASS (fixture data only, no Rust or DNS traffic)")


if __name__ == "__main__":
    main()
