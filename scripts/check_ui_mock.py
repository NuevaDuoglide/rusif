#!/usr/bin/env python3
"""Test the embedded browser UI against a deterministic *mock* API.
This is not a Rust runtime or DNS test. Requires Python Playwright + Chromium.
"""
import json
import os
import shutil
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

from playwright.sync_api import expect, sync_playwright

ROOT = Path(__file__).resolve().parents[1]
WEB = ROOT / "web"
SHOTS = ROOT / "docs" / "screenshots"


class Fixture(BaseHTTPRequestHandler):
    def log_message(self, *_args):
        pass

    def send_payload(self, status, content_type, body):
        self.send_response(status)
        self.send_header("Content-Type", content_type)
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Content-Security-Policy", "default-src 'self'; script-src 'self'; style-src 'self'; connect-src 'self'; object-src 'none'; base-uri 'none'; frame-ancestors 'none'; form-action 'self'")
        self.end_headers()
        self.wfile.write(body)

    def send_json(self, status, value):
        self.send_payload(status, "application/json", json.dumps(value).encode())

    def do_GET(self):
        files = {
            "/": ("index.html", "text/html; charset=utf-8"),
            "/assets/app.css": ("app.css", "text/css; charset=utf-8"),
            "/assets/app.js": ("app.js", "text/javascript; charset=utf-8"),
        }
        if self.path in files:
            name, mime = files[self.path]
            self.send_payload(200, mime, (WEB / name).read_bytes())
        elif self.path == "/api/v1/health":
            self.send_json(200, {
                "name": "Rusif", "version": "0.1.0", "stage": 1,
                "mode": "local", "status": "ready", "measurement_enabled": False,
            })
        else:
            self.send_json(404, {"error": {"message": "Not found"}})

    def do_POST(self):
        if self.path != "/api/v1/plans":
            self.send_json(501, {"error": {"message": "No live scanning in UI fixture"}})
            return
        body = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        if any("://" in name for name in body["domains"]):
            self.send_json(400, {"error": {
                "code": "invalid_config", "field": "domains", "message": "Invalid DNS hostname",
            }})
            return
        domains = list(dict.fromkeys(name.strip().lower().rstrip(".") + "." for name in body["domains"]))
        qtypes = list(dict.fromkeys(body["qtypes"]))
        self.send_json(200, {
            **body, "domains": domains, "qtypes": qtypes, "stage": 1, "dry_run": True,
            "planned_attempts": len(domains) * len(body["resolvers"]) * len(qtypes) * body["attempts"],
            "overall_budget_ms": 90000,
        })


def main():
    server = ThreadingHTTPServer(("127.0.0.1", 0), Fixture)
    thread = threading.Thread(target=server.serve_forever, daemon=True)
    thread.start()
    url = f"http://127.0.0.1:{server.server_port}"
    SHOTS.mkdir(exist_ok=True)
    errors = []
    try:
        with sync_playwright() as p:
            args = {"headless": True, "args": ["--no-sandbox"]}
            executable = os.environ.get("CHROMIUM_PATH")
            if not executable and not Path(p.chromium.executable_path).is_file():
                executable = shutil.which("chromium")
            if executable:
                args["executable_path"] = executable
            browser = p.chromium.launch(**args)
            page = browser.new_page(viewport={"width": 1440, "height": 1000}, accept_downloads=True)
            page.on("pageerror", lambda error: errors.append(str(error)))
            page.goto(url)
            expect(page.locator("#runtime-status")).to_have_text("LOCAL / READY")
            expect(page.locator("#planned-count")).to_have_text("30")
            expect(page.get_by_role("button", name="Validate plan")).to_be_enabled()
            page.screenshot(path=str(SHOTS / "stage1_mock_desktop.png"), full_page=True)
            print("PASS: desktop shell, health fixture, default workload")

            page.locator('input[value="AAAA"]').check()
            expect(page.locator("#planned-count")).to_have_text("60")
            page.get_by_text("Advanced settings", exact=True).click()
            expect(page.locator("#timeout")).to_be_visible()
            page.get_by_role("button", name="Validate plan").click()
            expect(page.locator("#plan-panel")).to_be_visible()
            expect(page.locator("#plan-attempts")).to_have_text("60")
            page.screenshot(path=str(SHOTS / "stage1_mock_validated_plan.png"), full_page=True)
            print("PASS: record selection, advanced settings, validated fixture response")

            with page.expect_download() as download:
                page.get_by_role("button", name="Download plan JSON").click()
            downloaded = json.loads(Path(download.value.path()).read_text())
            assert downloaded["dry_run"] is True
            assert downloaded["planned_attempts"] == 60
            print("PASS: downloadable JSON configuration artifact")

            page.locator("#domains").fill("https://example.com")
            expect(page.locator("#plan-panel")).to_be_hidden()
            page.get_by_role("button", name="Validate plan").click()
            expect(page.locator("#form-message")).to_contain_text("Invalid DNS hostname")
            print("PASS: stale plan hidden, server validation error displayed")

            page.get_by_role("button", name="Restore examples").click()
            page.locator("#custom-enabled").check()
            expect(page.locator("#custom-endpoint")).to_be_editable()
            page.locator("#custom-endpoint").fill("127.0.0.1:5353")
            expect(page.locator("#planned-count")).to_have_text("90")
            page.locator("#custom-enabled").uncheck()
            expect(page.locator("#custom-fields")).to_be_hidden()
            page.locator("#domains").fill("\n".join(f"host{i}.example" for i in range(10)))
            page.locator("#attempts").fill("10")
            expect(page.locator("#planned-count")).to_have_text("400")
            expect(page.get_by_role("button", name="Validate plan")).to_be_disabled()
            print("PASS: custom resolver controls and workload limit")

            page.get_by_role("link", name="Results", exact=True).click()
            expect(page.get_by_role("heading", name="No measurements yet")).to_be_visible()
            page.get_by_role("link", name="About", exact=True).click()
            expect(page.get_by_role("heading", name="About Rusif")).to_be_visible()
            print("PASS: navigation and honest empty results state")

            mobile = browser.new_page(viewport={"width": 390, "height": 844}, is_mobile=True, has_touch=True)
            mobile.goto(url)
            expect(mobile.locator("#runtime-status")).to_have_text("LOCAL / READY")
            assert mobile.evaluate("document.documentElement.scrollWidth <= window.innerWidth")
            mobile.screenshot(path=str(SHOTS / "stage1_mock_mobile.png"), full_page=True)
            print("PASS: narrow viewport without horizontal page overflow")

            offline = browser.new_page()
            offline.route("**/api/v1/health", lambda route: route.abort())
            offline.goto(url)
            expect(offline.locator("#runtime-status")).to_have_text("BACKEND OFFLINE")
            expect(offline.get_by_role("button", name="Validate plan")).to_be_disabled()
            print("PASS: offline backend handling")
            assert not errors, errors
            browser.close()
    finally:
        server.shutdown()
        server.server_close()
    print("UI MOCK CHECK: PASS — fixture only, Rust runtime not exercised.")


if __name__ == "__main__":
    main()
