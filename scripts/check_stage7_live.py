#!/usr/bin/env python3
"""Production Rust HTTP analytics + CSV + actual browser export, loopback only."""
from contextlib import ExitStack
import csv
import io
import json
import math
from pathlib import Path
import socket
import subprocess
import sys
import time
from urllib.error import HTTPError
from urllib.request import ProxyHandler, Request, build_opener

sys.dont_write_bytecode = True
from playwright.sync_api import expect, sync_playwright
from check_ui_mock import launch_args
from mock_dns_server import mock_resolver

ROOT=Path(__file__).resolve().parents[1]
REPORTS=ROOT/"reports"
BIN=ROOT/"target"/"release"/("rusif.exe" if sys.platform=="win32" else "rusif")


def verify_csv(report, raw):
    reader=csv.DictReader(io.StringIO(raw.decode("utf-8"),newline=""))
    rows=list(reader)
    run=report["run"]
    assert len(reader.fieldnames)==30
    assert len(rows)==run["counts"]["planned"]==len(run["samples"])
    for row,sample in zip(rows,run["samples"]):
        assert row["report_id"]==report["report_id"]
        assert int(row["sequence"])==sample["sequence"]
        assert row["domain"]==sample["job"]["domain"] and row["qtype"]==sample["job"]["qtype"]
        assert row["resolver_endpoint"]==sample["job"]["resolver"]["endpoint"]
        assert row["sample_status"]==sample["status"]
        attempt=sample["attempt"]
        if attempt is None:
            assert row["outcome"]==row["elapsed_ms"]==row["reply_latency_ms"]==""
        else:
            assert row["outcome"]==attempt["outcome"]
            assert math.isclose(float(row["elapsed_ms"]),attempt["elapsed_ms"],rel_tol=1e-12,abs_tol=1e-12)
            if attempt["response"] is not None:
                assert row["rcode_name"]==attempt["response"]["rcode_name"]
                assert row["observed_addresses"]=="|".join(attempt["response"]["observed_addresses"])
            if attempt["outcome"]=="response":
                assert math.isclose(float(row["reply_latency_ms"]),attempt["elapsed_ms"],rel_tol=1e-12)
            else:
                assert row["reply_latency_ms"]==""
    return rows


def main():
    if not BIN.is_file():
        raise RuntimeError("Build production release first")
    REPORTS.mkdir(exist_ok=True)
    with socket.socket(socket.AF_INET,socket.SOCK_STREAM) as sock:
        sock.bind(("127.0.0.1",0))
        port=sock.getsockname()[1]
    base=f"http://127.0.0.1:{port}"
    opener=build_opener(ProxyHandler({}))

    def fetch(path,data=None):
        req=Request(base+path,data=None if data is None else json.dumps(data).encode(),
                    headers={} if data is None else {"Content-Type":"application/json"})
        try:
            with opener.open(req,timeout=20) as res:
                return res.status,res.headers,res.read()
        except HTTPError as res:
            return res.code,res.headers,res.read()

    def get_json(path,data=None):
        status,_,raw=fetch(path,data)
        assert status==200,(path,status,raw[:500])
        return json.loads(raw),raw

    proc=subprocess.Popen([str(BIN),"serve","--port",str(port)],cwd=ROOT,stdout=subprocess.PIPE,stderr=subprocess.STDOUT,text=True)
    try:
        for _ in range(50):
            if proc.poll() is not None:
                raise RuntimeError("Rust server exited")
            try:
                health,_=get_json("/api/v1/health")
                assert health["csv_enabled"] is True and health["analytics_version"]==1
                break
            except OSError:
                time.sleep(.1)
        else:
            raise RuntimeError("Health not ready")
        with ExitStack() as stack:
            modes=["full","truncate","nxdomain","silent"]
            resolvers=[{"name":m,"endpoint":f"127.0.0.1:{stack.enter_context(mock_resolver(m))}"} for m in modes]
            config={"domains":["example.com"],"resolvers":resolvers,"qtypes":["A","AAAA"],"attempts":2,
                    "timeout_ms":650,"concurrency":4,"transport":"auto"}
            report,json_bytes=get_json("/api/v1/scans",config)
            a=report["analytics"]["overall"]
            assert a["planned"]==a["completed"]==16 and a["valid_replies"]==12 and a["address_replies"]==8
            assert a["rcodes"]=={"NOERROR":8,"NXDOMAIN":4}
            assert a["outcomes"]["timeout"]==4 and a["outcomes"]["nonzero_rcode"]==4
            assert sum(a["outcomes"].values())==16 and a["tcp_fallbacks"]==4
            assert a["reply_rate_pct"]==75.0 and a["timeout_rate_pct"]==25.0 and a["address_yield_pct"]==50.0
            assert a["latency"]["sample_size"]==12 and len(report["analytics"]["per_query"])==2
            status,headers,raw=fetch(report["csv_url"])
            assert status==200 and headers["Content-Type"].startswith("text/csv")
            assert "attachment" in headers["Content-Disposition"]
            rows=verify_csv(report,raw)
            assert sum(row["outcome"]=="timeout" for row in rows)==4
            print("PASS: real mixed resolver analytics and exact JSON-to-CSV row mapping")
            with sync_playwright() as p:
                browser=p.chromium.launch(**launch_args(p))
                page=browser.new_page(viewport={"width":1440,"height":1000},accept_downloads=True)
                errors=[]
                page.on("pageerror",lambda error:errors.append(str(error)))
                page.goto(base+"#results")
                expect(page.locator("#analytics-panel")).to_be_visible()
                expect(page.locator("#analytic-address-yield")).to_have_text("50.0%")
                expect(page.locator("#analytic-timeout-rate")).to_have_text("25.0%")
                expect(page.locator("#rcode-columns")).to_contain_text("NXDOMAIN")
                expect(page.locator("#outcome-rows")).to_contain_text("Direct timeout")
                expect(page.locator("#advanced-resolver-rows tr")).to_have_count(4)
                expect(page.locator("#query-analytics-rows tr")).to_have_count(2)
                with page.expect_download() as download:
                    page.get_by_role("button",name="Download CSV",exact=True).click()
                assert Path(download.value.path()).read_bytes()==raw
                page.screenshot(path=str(REPORTS/"stage7_live_analytics.png"),full_page=True)
                with page.expect_download() as download:
                    page.get_by_role("button",name="Download JSON",exact=True).click()
                assert json.loads(Path(download.value.path()).read_text())==report
                # New scan replaces prior retained bytes; cached browser copy
                # must not accidentally download a different scan's CSV.
                next_config={**config,"resolvers":resolvers[:1],"attempts":1}
                newer,_=get_json("/api/v1/scans",next_config)
                assert fetch(report["csv_url"])[0]==404
                page.get_by_role("button",name="Download CSV",exact=True).click()
                expect(page.locator("#results-message")).to_contain_text("Report no longer retained")
                page.get_by_role("button",name="Load latest").click()
                expect(page.locator("#report-identity")).to_contain_text(newer["report_id"])
                expect(page.locator("#analytic-address-yield")).to_have_text("100.0%")
                mobile=browser.new_page(viewport={"width":390,"height":844},is_mobile=True,has_touch=True)
                mobile.goto(base+"#results")
                expect(mobile.locator("#analytics-panel")).to_be_visible()
                assert mobile.evaluate("document.documentElement.scrollWidth <= window.innerWidth")
                assert not errors,errors
                browser.close()
                print("PASS: actual browser analytics, both downloads, stale CSV rejection and mobile")
            (REPORTS/"stage7_live_report.json").write_bytes(json_bytes+b"\n")
            (REPORTS/"stage7_live_samples.csv").write_bytes(raw)
            (REPORTS/"stage7_live_evidence.json").write_text(json.dumps({
                "evidence_type":"actual_rust_http_browser_loopback_dns_fixture",
                "report_id":report["report_id"],"sample_rows":len(rows),"external_dns":False
            },indent=2)+"\n")
    finally:
        if proc.poll() is None:
            proc.terminate()
        try:
            logs=proc.communicate(timeout=5)[0]
        except subprocess.TimeoutExpired:
            proc.kill()
            logs=proc.communicate()[0]
        print(logs.strip())
    print("STAGE 7 LIVE: PASS (Rust API, CSV, browser, independent loopback DNS fixtures)")


if __name__=="__main__":
    main()
