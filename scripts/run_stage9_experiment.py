#!/usr/bin/env python3
"""Capture and verify Rusif experiments; public DNS requires explicit opt-in."""
from argparse import ArgumentParser
from collections import Counter
from contextlib import contextmanager, ExitStack
import csv
from datetime import datetime, timezone
import hashlib
import io
import itertools
import json
import math
from pathlib import Path
import re
import socket
import statistics
import subprocess
import sys
import time
from urllib.error import HTTPError
from urllib.request import ProxyHandler, Request, build_opener

sys.dont_write_bytecode = True
from mock_dns_server import mock_resolver

ROOT = Path(__file__).resolve().parents[1]
BIN = ROOT / "target" / "release" / "rusif"
API = "/api/v1"
DOMAINS = ["example.com", "iana.org"]
PUBLIC = [
    {"name": "cloudflare", "endpoint": "1.1.1.1:53"},
    {"name": "google", "endpoint": "8.8.8.8:53"},
]
ROUNDS = 2
STATUSES = ("completed", "not_started", "budget_cancelled", "engine_error")
FIELDS = [
    "network", "resolver", "endpoint", "rounds", "planned", "completed",
    "valid_replies", "address_replies", "timeouts", "incomplete",
    "reply_rate_pct", "address_yield_pct", "timeout_rate_pct",
    "latency_n", "p50_ms", "p95_ms", "mean_ms", "min_ms", "max_ms",
    "tcp_fallbacks", "rcodes",
]


def require(condition, message):
    if not condition:
        raise ValueError(message)


def now():
    return datetime.now(timezone.utc).isoformat()


def json_bytes(value):
    return (json.dumps(value, indent=2, ensure_ascii=False, allow_nan=False) + "\n").encode()


def write_json(path, value):
    path.write_bytes(json_bytes(value))


def sha(path):
    digest = hashlib.sha256()
    with path.open("rb") as stream:
        for chunk in iter(lambda: stream.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def git_head():
    return subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT, text=True).strip()


def config(resolvers, round_no):
    ordered = resolvers if round_no == 1 else list(reversed(resolvers))
    return {
        "domains": list(DOMAINS), "resolvers": ordered, "qtypes": ["A", "AAAA"],
        "attempts": 3, "timeout_ms": 2000, "concurrency": 2, "transport": "auto",
    }


class Client:
    def __init__(self, port):
        self.base = f"http://127.0.0.1:{port}"
        self.opener = build_opener(ProxyHandler({}))

    def fetch(self, path, data=None, timeout=120):
        require(path.startswith(API + "/") and not path.startswith("//"), "Non-local API path")
        headers = {"Content-Type": "application/json"} if data is not None else {}
        req = Request(self.base + path, data=None if data is None else json_bytes(data), headers=headers)
        try:
            with self.opener.open(req, timeout=timeout) as response:
                require(response.status == 200, f"{path}: HTTP {response.status}")
                return response.read(), response.headers
        except HTTPError as error:
            raise RuntimeError(f"{path}: HTTP {error.code}: {error.read(1000).decode(errors='replace')}") from error

    def json(self, path, data=None, timeout=120):
        raw, headers = self.fetch(path, data, timeout)
        require(headers["Content-Type"].startswith("application/json"), f"Unexpected JSON MIME at {path}")
        return json.loads(raw), raw


@contextmanager
def server(folder):
    require(BIN.is_file(), "Release binary missing. Run cargo build --locked --release --target-dir target")
    with (folder / "server.log").open("a", encoding="utf-8") as log:
        for _ in range(3):
            with socket.socket() as sock:
                sock.bind(("127.0.0.1", 0))
                port = sock.getsockname()[1]
            client = Client(port)
            proc = subprocess.Popen([str(BIN), "serve", "--port", str(port)], cwd=ROOT,
                                    stdout=log, stderr=subprocess.STDOUT)
            try:
                for _ in range(60):
                    if proc.poll() is not None:
                        break
                    try:
                        health, _ = client.json(API + "/health", timeout=2)
                    except (OSError, RuntimeError, ValueError):
                        time.sleep(0.1)
                        continue
                    if (health.get("name") == "Rusif" and health.get("csv_enabled") is True
                            and health.get("mode") == "local" and not health.get("scan_busy")
                            and proc.poll() is None):
                        yield client, health
                        return
                    time.sleep(0.1)
            finally:
                if proc.poll() is None:
                    proc.terminate()
                    try:
                        proc.wait(timeout=5)
                    except subprocess.TimeoutExpired:
                        proc.kill()
                        proc.wait()
    raise RuntimeError("Unable to start local release server; inspect server.log")


def metrics(samples):
    statuses = Counter(s["status"] for s in samples)
    require(set(statuses) <= set(STATUSES), "Unknown sample status")
    valid = addresses = timeouts = fallbacks = 0
    latencies, rcodes = [], Counter()
    for sample in samples:
        attempt = sample.get("attempt")
        if sample["status"] != "completed":
            require(attempt is None, "Incomplete job unexpectedly has attempt evidence")
            continue
        require(isinstance(attempt, dict), "Completed sample missing attempt evidence")
        outcome = attempt["outcome"]
        fallbacks += bool(attempt["tcp_fallback"])
        if outcome == "timeout" or (
            outcome == "tcp_fallback_failed" and (attempt.get("failure") or {}).get("kind") == "timeout"
        ):
            timeouts += 1
        if outcome == "response":
            response = attempt.get("response")
            require(isinstance(response, dict), "Response outcome missing parsed DNS response")
            delay = attempt["elapsed_ms"]
            require(isinstance(delay, (int, float)) and math.isfinite(delay) and delay >= 0, "Invalid latency")
            latencies.append(delay)
            valid += 1
            rcodes[response["rcode_name"]] += 1
            addresses += bool(response["rcode"] == 0 and response["observed_addresses"])
    completed = statuses["completed"]
    latencies.sort()
    n = len(latencies)
    return {
        "planned": len(samples), "completed": completed, "valid_replies": valid,
        "address_replies": addresses, "timeouts": timeouts, "incomplete": len(samples) - completed,
        "reply_rate_pct": 100 * valid / completed if completed else None,
        "address_yield_pct": 100 * addresses / completed if completed else None,
        "timeout_rate_pct": 100 * timeouts / completed if completed else None,
        "latency_n": n, "p50_ms": statistics.median(latencies) if n else None,
        "p95_ms": latencies[math.ceil(0.95 * n) - 1] if n else None,
        "mean_ms": statistics.mean(latencies) if n else None,
        "min_ms": latencies[0] if n else None, "max_ms": latencies[-1] if n else None,
        "tcp_fallbacks": fallbacks, "rcodes": dict(sorted(rcodes.items())),
    }


def equal_number(left, right):
    if left is None or right is None:
        return left is None and right is None
    return math.isclose(left, right, rel_tol=1e-10, abs_tol=1e-10)


def check_breakdown(actual, observed):
    for field in ("planned", "completed", "valid_replies", "address_replies", "tcp_fallbacks", "rcodes"):
        require(actual[field] == observed[field], f"Analytics mismatch: {field}")
    for field in ("reply_rate_pct", "address_yield_pct", "timeout_rate_pct"):
        require(equal_number(actual[field], observed[field]), f"Analytics rate mismatch: {field}")
    require(sum(actual["outcomes"].values()) == observed["planned"], "Outcome total mismatch")
    require(actual["outcomes"]["timeout"] + actual["fallback_timeouts"] == observed["timeouts"], "Timeout total mismatch")
    latency = actual["latency"]
    if observed["latency_n"] == 0:
        require(latency is None, "Missing replies must have null latency")
    else:
        require(latency["sample_size"] == observed["latency_n"], "Latency sample size mismatch")
        for field in ("p50_ms", "p95_ms", "mean_ms", "min_ms", "max_ms"):
            require(equal_number(latency[field], observed[field]), f"Latency mismatch: {field}")


def validate_round(cfg, plan, report, csv_raw):
    require(report["stage"] == 5 and report["schema_version"] == 1, "Unexpected report contract")
    rid = report["report_id"]
    require(re.fullmatch(r"[0-9a-f]{32}", rid) is not None, "Invalid report ID")
    require(report["csv_url"] == f"{API}/scans/{rid}/samples.csv", "Unexpected CSV path")
    require(report["report_url"] == f"{API}/scans/{rid}/report.json", "Unexpected JSON path")
    require(plan["domains"] == [d + "." for d in DOMAINS], "Normalized domain mismatch")
    for key in ("resolvers", "qtypes", "attempts", "timeout_ms", "concurrency", "transport"):
        require(plan[key] == cfg[key], f"Plan/config mismatch: {key}")
    expected = list(itertools.product(range(1, cfg["attempts"] + 1), plan["domains"], cfg["qtypes"], cfg["resolvers"]))
    run = report["run"]
    require(run["measurement_vantage_point"] == "local_rust_process", "Unexpected measurement vantage point")
    require(run["plan"] == plan, "Scan plan differs from validated plan")
    samples, counts = run["samples"], run["counts"]
    require(len(samples) == counts["planned"] == plan["planned_attempts"] == len(expected) == 24, "Planned count mismatch")
    statuses = Counter(sample["status"] for sample in samples)
    for status, field in (("completed", "completed"), ("not_started", "not_started"),
                          ("budget_cancelled", "budget_cancelled"), ("engine_error", "engine_errors")):
        require(statuses[status] == counts[field], f"Status count mismatch: {status}")
    reader = csv.DictReader(io.StringIO(csv_raw.decode("utf-8"), newline=""))
    rows = list(reader)
    require(len(reader.fieldnames or []) == 30 and len(rows) == len(samples), "CSV shape mismatch")
    for i, (sample, row, job_expected) in enumerate(zip(samples, rows, expected), 1):
        attempt_no, domain, qtype, resolver = job_expected
        job = sample["job"]
        require((job["attempt"], job["domain"], job["qtype"], job["resolver"]) ==
                (attempt_no, domain, qtype, resolver), f"Unexpected job {i}")
        expected_cells = {
            "report_id": rid, "sequence": str(i), "domain": domain, "qtype": qtype,
            "resolver_name": resolver["name"], "resolver_endpoint": resolver["endpoint"],
            "attempt_number": str(attempt_no), "sample_status": sample["status"],
        }
        require(sample["sequence"] == i and all(row[key] == value for key, value in expected_cells.items()),
                f"CSV identity mismatch at row {i}")
        attempt = sample.get("attempt")
        if not attempt:
            require(row["outcome"] == row["elapsed_ms"] == row["reply_latency_ms"] == "", f"Incorrect blank CSV row {i}")
            continue
        require(row["outcome"] == attempt["outcome"], f"CSV outcome mismatch at row {i}")
        require(equal_number(float(row["elapsed_ms"]), attempt["elapsed_ms"]), f"CSV duration mismatch at row {i}")
        require(row["tcp_fallback"] == str(attempt["tcp_fallback"]).lower(), f"CSV fallback mismatch at row {i}")
        if attempt["outcome"] == "response":
            response = attempt["response"]
            require(equal_number(float(row["reply_latency_ms"]), attempt["elapsed_ms"]), f"CSV latency mismatch at row {i}")
            require(row["rcode_name"] == response["rcode_name"] and
                    row["observed_addresses"] == "|".join(response["observed_addresses"]), f"CSV DNS mismatch at row {i}")
        else:
            require(row["reply_latency_ms"] == "", f"Failed sample has reply latency at row {i}")
    check_breakdown(report["analytics"]["overall"], metrics(samples))
    resolver_analytics = report["analytics"]["per_resolver"]
    require(len(resolver_analytics) == len(cfg["resolvers"]), "Missing resolver analytics")
    for entry in resolver_analytics:
        subset = [s for s in samples if s["job"]["resolver"] == entry["resolver"]]
        require(len(subset) == 12, "Unexpected resolver sample count")
        check_breakdown(entry["breakdown"], metrics(subset))
    require({r["resolver"]["name"] for r in resolver_analytics} == {r["name"] for r in cfg["resolvers"]},
            "Resolver analytics identity mismatch")
    return samples


def summary_rows(label, resolvers, all_samples):
    return [
        {"network": label, "resolver": r["name"], "endpoint": r["endpoint"], "rounds": ROUNDS,
         **metrics([s for s in all_samples if s["job"]["resolver"] == r])}
        for r in resolvers
    ]


def csv_summary(rows):
    buffer = io.StringIO(newline="")
    writer = csv.DictWriter(buffer, fieldnames=FIELDS, lineterminator="\n")
    writer.writeheader()
    for row in rows:
        writer.writerow({**row, "rcodes": json.dumps(row["rcodes"], sort_keys=True)})
    return buffer.getvalue().encode()


def display(number):
    return "N/A" if number is None else f"{number:.2f}"


def table(rows):
    lines = [
        "| Network | Resolver | Completed/planned | Valid replies | Reply % | Address % | Timeout % | P50 ms | P95 ms | Latency n |",
        "|---|---|---:|---:|---:|---:|---:|---:|---:|---:|",
    ]
    for row in rows:
        lines.append(f"| {row['network']} | {row['resolver']} | {row['completed']}/{row['planned']} | "
                     f"{row['valid_replies']} | {display(row['reply_rate_pct'])} | {display(row['address_yield_pct'])} | "
                     f"{display(row['timeout_rate_pct'])} | {display(row['p50_ms'])} | {display(row['p95_ms'])} | {row['latency_n']} |")
    return "\n".join(lines)


def summary_md(manifest, rows):
    profile = manifest["profile"]
    scope = "Loopback fixture; not Internet performance." if profile == "loopback" else "Observed from the local computer and user-labelled network."
    return (
        f"# Rusif experiment — {manifest['network_label']}\n\n"
        f"- Profile: {profile}\n- UTC start: {manifest['started_at_utc']}\n"
        f"- UTC finish: {manifest['finished_at_utc']}\n- Git HEAD: {manifest['source_head']}\n"
        f"- Scope: {scope}\n- Two rounds, opposite resolver order, 48 planned logical jobs.\n\n"
        + table(rows) + "\n\n"
        "Rates use completed attempts. Latency uses only valid complete DNS replies; "
        "P50 and P95 are pooled from raw observations (nearest-rank P95), not averages of round percentiles. "
        "No reply gives N/A latency. Incomplete jobs remain in the denominators for completion coverage. "
        "Caching, route, protocol fallback and transient conditions can affect observations. "
        "These samples do not establish general resolver rankings, interference, or a causal network effect.\n"
    ).encode()


def record_files(folder, names):
    return {name: sha(folder / name) for name in names}


def verify(folder, expected_profile=None):
    manifest = json.loads((folder / "manifest.json").read_bytes())
    require(manifest["schema_version"] == 1 and manifest["state"] == "complete", "Experiment capture is incomplete")
    require(manifest["profile"] in ("public", "loopback"), "Unknown profile")
    if expected_profile:
        require(manifest["profile"] == expected_profile, f"Expected {expected_profile} profile")
    require(re.fullmatch(r"[A-Za-z0-9_-]{1,32}", manifest["network_label"]) is not None, "Invalid network label")
    require(manifest["rounds"] == ROUNDS and len(manifest["captures"]) == ROUNDS, "Missing rounds")
    resolvers = manifest["resolvers"]
    if manifest["profile"] == "public":
        require(resolvers == PUBLIC and manifest["public_dns_opt_in"] is True, "Unexpected public resolver configuration")
    else:
        require([r["name"] for r in resolvers] == ["local_full", "local_truncate"], "Unexpected fixture names")
        require(all(re.fullmatch(r"127\.0\.0\.1:[1-9][0-9]{0,4}", r["endpoint"]) for r in resolvers),
                "Non-loopback fixture endpoint")
    files = ["health.json", "summary.csv", "summary.md"]
    samples, ids = [], set()
    for no, capture in enumerate(manifest["captures"], 1):
        name = f"round_{no:02d}"
        require(capture["round"] == no and capture["directory"] == name, "Invalid round directory")
        paths = [f"{name}/{file}" for file in ("config.json", "plan.json", "report.json", "samples.csv")]
        files.extend(paths)
        cfg, plan, report = [json.loads((folder / path).read_bytes()) for path in paths[:3]]
        require(cfg == config(resolvers, no), "Unexpected round configuration")
        require(report["report_id"] == capture["report_id"] and report["report_id"] not in ids, "Duplicate/mismatched report ID")
        ids.add(report["report_id"])
        run_samples = validate_round(cfg, plan, report, (folder / paths[3]).read_bytes())
        if manifest["profile"] == "loopback":
            a = report["analytics"]["overall"]
            require(a["completed"] == a["valid_replies"] == a["address_replies"] == 24 and a["tcp_fallbacks"] == 12,
                    "Loopback fixture did not return expected observations")
        samples.extend(run_samples)
    require(manifest["sha256"] == record_files(folder, files), "Evidence checksum mismatch")
    rows = summary_rows(manifest["network_label"], resolvers, samples)
    require((folder / "summary.csv").read_bytes() == csv_summary(rows), "Summary CSV differs from raw samples")
    require((folder / "summary.md").read_bytes() == summary_md(manifest, rows), "Summary Markdown differs from raw samples")
    return manifest, rows


def run_capture(args):
    require(re.fullmatch(r"[A-Za-z0-9_-]{1,32}", args.network_label) is not None,
            "Network label must contain 1–32 letters, digits, hyphens or underscores")
    require(args.profile != "public" or args.allow_public_dns, "Public profile requires --allow-public-dns")
    require(BIN.is_file(), "Build release first: cargo build --locked --release --target-dir target")
    require(args.profile == "public" or not args.allow_public_dns, "--allow-public-dns is only for the public profile")
    folder = args.output.resolve()
    folder.mkdir(parents=True, exist_ok=False)
    manifest = {
        "schema_version": 1, "state": "running", "profile": args.profile,
        "network_label": args.network_label, "public_dns_opt_in": args.profile == "public",
        "started_at_utc": now(), "source_head": git_head(), "binary_sha256": sha(BIN),
        "rounds": ROUNDS, "captures": [],
    }
    write_json(folder / "manifest.json", manifest)
    samples = []
    files = ["health.json"]
    with ExitStack() as stack:
        if args.profile == "loopback":
            resolvers = [
                {"name": "local_full", "endpoint": f"127.0.0.1:{stack.enter_context(mock_resolver('full'))}"},
                {"name": "local_truncate", "endpoint": f"127.0.0.1:{stack.enter_context(mock_resolver('truncate'))}"},
            ]
        else:
            resolvers = PUBLIC
        manifest["resolvers"] = resolvers
        write_json(folder / "manifest.json", manifest)
        client, health = stack.enter_context(server(folder))
        write_json(folder / "health.json", health)
        for no in range(1, ROUNDS + 1):
            name = f"round_{no:02d}"
            directory = folder / name
            directory.mkdir()
            cfg = config(resolvers, no)
            write_json(directory / "config.json", cfg)
            plan, raw_plan = client.json(API + "/plans", cfg)
            (directory / "plan.json").write_bytes(raw_plan)
            require(plan["planned_attempts"] == 24, "Unexpected plan workload; not scanning")
            print(f"Round {no}/{ROUNDS}: 24 planned attempts; {args.profile} profile", flush=True)
            report, raw_report = client.json(API + "/scans", cfg)
            (directory / "report.json").write_bytes(raw_report)
            rid = report["report_id"]
            require(re.fullmatch(r"[0-9a-f]{32}", rid) is not None, "Invalid report ID")
            path = f"{API}/scans/{rid}/samples.csv"
            raw_csv, headers = client.fetch(path)
            require(headers["Content-Type"].startswith("text/csv"), "Unexpected CSV content type")
            (directory / "samples.csv").write_bytes(raw_csv)
            samples.extend(validate_round(cfg, plan, report, raw_csv))
            manifest["captures"].append({"round": no, "directory": name, "report_id": rid})
            write_json(folder / "manifest.json", manifest)
            files.extend(f"{name}/{f}" for f in ("config.json", "plan.json", "report.json", "samples.csv"))
            print(f"Captured round {no}: {report['run']['counts']['completed']}/24 completed, "
                  f"{report['analytics']['overall']['valid_replies']} valid replies", flush=True)
            if no < ROUNDS:
                time.sleep(1)
    manifest["finished_at_utc"] = now()
    rows = summary_rows(args.network_label, resolvers, samples)
    (folder / "summary.csv").write_bytes(csv_summary(rows))
    (folder / "summary.md").write_bytes(summary_md(manifest, rows))
    manifest["sha256"] = record_files(folder, files + ["summary.csv", "summary.md"])
    manifest["state"] = "complete"
    write_json(folder / "manifest.json", manifest)
    try:
        verify(folder, args.profile)
    except Exception:
        manifest["state"] = "verification_failed"
        write_json(folder / "manifest.json", manifest)
        raise
    print(table(rows))
    print(f"EXPERIMENT CAPTURED AND VERIFIED: {folder}")


def self_test():
    # Pure synthetic metric tests; no files, DNS, or production evidence.
    def sample(delay=None, outcome="response", status="completed", rcode=0, fallback=False):
        attempt = None
        if status == "completed":
            attempt = {
                "outcome": outcome, "elapsed_ms": delay, "tcp_fallback": fallback,
                "response": {"rcode": rcode, "rcode_name": "NOERROR" if rcode == 0 else "NXDOMAIN",
                             "observed_addresses": ["192.0.2.10"] if rcode == 0 else []} if outcome == "response" else None,
                "failure": {"kind": "timeout"} if outcome in ("timeout", "tcp_fallback_failed") else None,
            }
        return {"status": status, "attempt": attempt}
    result = metrics([sample(1), sample(3), sample(9, rcode=3), sample(2000, "timeout"),
                      sample(2000, "tcp_fallback_failed", fallback=True), sample(status="not_started")])
    require(result["planned"] == 6 and result["completed"] == 5 and result["valid_replies"] == 3, "Count self-test")
    require(result["address_replies"] == 2 and result["timeouts"] == 2 and result["tcp_fallbacks"] == 1, "Outcome self-test")
    require(result["p50_ms"] == 3 and result["p95_ms"] == 9 and result["latency_n"] == 3, "Percentile self-test")
    require(result["reply_rate_pct"] == 60 and result["timeout_rate_pct"] == 40, "Rate self-test")
    require(metrics([sample(status="not_started")])["reply_rate_pct"] is None, "Null rate self-test")
    require(metrics([sample(2000, "timeout")])["p95_ms"] is None, "Null latency self-test")
    require(config(PUBLIC, 2)["resolvers"] == list(reversed(PUBLIC)), "Round order self-test")
    print("PASS: pure synthetic count, percentile, null-value, fallback and round-order tests")


def main():
    parser = ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    run = commands.add_parser("run")
    run.add_argument("--profile", choices=["loopback", "public"], required=True)
    run.add_argument("--network-label", required=True)
    run.add_argument("--output", type=Path, required=True)
    run.add_argument("--allow-public-dns", action="store_true")
    check = commands.add_parser("verify")
    check.add_argument("bundle", type=Path)
    check.add_argument("--profile", choices=["loopback", "public"])
    compare = commands.add_parser("compare")
    compare.add_argument("first", type=Path)
    compare.add_argument("second", type=Path)
    commands.add_parser("self-test")
    args = parser.parse_args()
    if args.command == "run":
        run_capture(args)
    elif args.command == "verify":
        manifest, rows = verify(args.bundle, args.profile)
        print(table(rows))
        print(f"EXPERIMENT VERIFIED: {manifest['profile']} ({args.bundle})")
    elif args.command == "compare":
        first, a = verify(args.first, "public")
        second, b = verify(args.second, "public")
        require(first["network_label"] != second["network_label"], "Use distinct network labels for comparison")
        print(table(a + b))
        print("\nObserved comparisons only; different times, caches and routes may confound network effects.")
        if first["binary_sha256"] != second["binary_sha256"]:
            print("Note: release binary hashes differ; record this additional experimental difference.")
    else:
        self_test()


if __name__ == "__main__":
    try:
        main()
    except (ValueError, OSError, RuntimeError, KeyError, TypeError) as error:
        print("EXPERIMENT ERROR:", error, file=sys.stderr)
        sys.exit(1)
