#!/usr/bin/env python3
"""Browser -> actual Rust release API -> two local UDP/TCP fixtures."""
from contextlib import ExitStack
import json
import os
from pathlib import Path
import socket
import subprocess
import sys
import time
from urllib.request import ProxyHandler, build_opener

sys.dont_write_bytecode = True
from playwright.sync_api import expect, sync_playwright
from check_ui_mock import launch_args
from mock_dns_server import mock_resolver

ROOT = Path(__file__).resolve().parents[1]
BIN = ROOT / "target" / "release" / ("rusif.exe" if sys.platform == "win32" else "rusif")
REPORTS = ROOT / "reports"


def main():
    if not BIN.is_file():
        raise RuntimeError(f"Release executable missing: {BIN}; run cargo build --locked --release --target-dir target")
    REPORTS.mkdir(exist_ok=True)
    with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as sock:
        sock.bind(("127.0.0.1",0))
        http_port=sock.getsockname()[1]
    base=f"http://127.0.0.1:{http_port}"
    opener=build_opener(ProxyHandler({}))
    proc=subprocess.Popen([str(BIN),"serve","--port",str(http_port)],cwd=ROOT,
                          stdout=subprocess.PIPE,stderr=subprocess.STDOUT,text=True)
    try:
        for _ in range(50):
            if proc.poll() is not None:
                raise RuntimeError("Rust server exited")
            try:
                with opener.open(base+"/api/v1/health",timeout=2) as res:
                    health=json.load(res)
                    assert health["stage"]==5 and health["measurement_enabled"]
                    break
            except OSError:
                time.sleep(.1)
        else:
            raise RuntimeError("Rust health endpoint did not start")
        with ExitStack() as stack:
            full=stack.enter_context(mock_resolver("full"))
            truncate=stack.enter_context(mock_resolver("truncate"))
            with sync_playwright() as p:
                browser=p.chromium.launch(**launch_args(p))
                page=browser.new_page(viewport={"width":1440,"height":1000},accept_downloads=True)
                errors=[]
                page.on("pageerror",lambda error:errors.append(str(error)))
                page.goto(base)
                expect(page.locator("#runtime-status")).to_have_text("LOCAL / READY")
                expect(page.locator("#run-button")).to_be_enabled()
                page.locator('input[name="resolver"][value="cloudflare"]').uncheck()
                page.locator('input[name="resolver"][value="google"]').uncheck()
                page.locator("#custom-enabled").check()
                page.locator("#custom-name").fill("local_full")
                page.locator("#custom-endpoint").fill(f"127.0.0.1:{full}")
                page.locator("#custom-enabled-2").check()
                page.locator("#custom-name-2").fill("local_truncate")
                page.locator("#custom-endpoint-2").fill(f"127.0.0.1:{truncate}")
                page.locator("#domains").fill("example.com")
                page.locator('input[name="qtype"][value="AAAA"]').check()
                page.locator("#attempts").fill("2")
                expect(page.locator("#planned-count")).to_have_text("8")
                page.screenshot(path=str(REPORTS/"stage6_live_configuration.png"),full_page=True)
                page.get_by_role("button",name="Validate plan").click()
                expect(page.locator("#plan-attempts")).to_have_text("8")
                page.get_by_role("button",name="Run scan",exact=True).click()
                expect(page.locator("#report-status")).to_have_text("Complete scan",timeout=15000)
                expect(page.locator("#metric-completed")).to_have_text("8")
                expect(page.locator("#metric-replies")).to_have_text("8")
                expect(page.locator("#metric-incomplete")).to_have_text("0")
                expect(page.locator("#resolver-rows tr")).to_have_count(2)
                expect(page.locator("#comparison-rows")).to_contain_text("Consistent")
                page.screenshot(path=str(REPORTS/"stage6_live_results.png"),full_page=True)
                with page.expect_download() as download:
                    page.get_by_role("button",name="Download JSON",exact=True).click()
                report=json.loads(Path(download.value.path()).read_text())
                with opener.open(base+"/api/v1/scans/latest",timeout=4) as res:
                    latest=json.load(res)
                assert latest==report
                assert report["run"]["measurement_vantage_point"]=="local_rust_process"
                assert report["run"]["counts"]["completed"]==8
                summaries={s["resolver"]["name"]:s for s in report["resolver_summaries"]}
                assert summaries["local_full"]["tcp_fallbacks"]==0
                assert summaries["local_truncate"]["tcp_fallbacks"]==4
                assert all(s["reply_rate_pct"]==100.0 for s in summaries.values())
                page.locator("#resolver-filter").select_option("local_truncate")
                expect(page.locator("#sample-count")).to_have_text("Showing 4 of 8 planned samples.")
                mobile=browser.new_page(viewport={"width":390,"height":844},is_mobile=True,has_touch=True)
                mobile.goto(base+"#results")
                expect(mobile.locator("#report-panel")).to_be_visible()
                assert mobile.evaluate("document.documentElement.scrollWidth <= window.innerWidth")
                mobile.screenshot(path=str(REPORTS/"stage6_live_mobile.png"),full_page=True)
                assert not errors, errors
                browser.close()
                (REPORTS/"stage6_live_loopback.json").write_text(json.dumps(report,indent=2)+"\n")
                (REPORTS/"stage6_live_evidence.json").write_text(json.dumps({
                    "evidence_type":"actual_rust_http_browser_loopback_dns_fixture",
                    "report_id":report["report_id"],"external_dns":False,
                    "screenshots":["stage6_live_configuration.png","stage6_live_results.png","stage6_live_mobile.png"]
                },indent=2)+"\n")
                print("PASS: real browser scan, Rust API, UDP/TCP, 8 complete samples, export, filters, mobile")
    finally:
        if proc.poll() is None:
            proc.terminate()
        try:
            logs=proc.communicate(timeout=5)[0]
        except subprocess.TimeoutExpired:
            proc.kill()
            logs=proc.communicate()[0]
        print(logs.strip())
    print("UI LIVE BROWSER: PASS (actual Rust process, local DNS fixtures, no external traffic)")


if __name__=="__main__":
    main()
