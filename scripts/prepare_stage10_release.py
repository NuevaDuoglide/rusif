#!/usr/bin/env python3
"""Promote verified Stage 8/9 evidence into a release-ready source repository."""
from argparse import ArgumentParser
from datetime import datetime, timezone
from importlib.metadata import version
from pathlib import Path
import hashlib
import json
import re
import struct
import subprocess
import sys

sys.dont_write_bytecode = True
import run_stage9_experiment as experiment

ROOT = Path(__file__).resolve().parents[1]
PUBLIC = ROOT / "docs/evidence/public"
GALLERY = ROOT / "docs/screenshots"
BEGIN = "<!-- EXPERIMENT:BEGIN -->"
END = "<!-- EXPERIMENT:END -->"
PLACEHOLDER = "Public experiment summary will be generated from verified local evidence during release preparation."
SHOTS = [
    ("stage8_configuration.png", "01-configuration.png", 1440),
    ("stage8_results_1440.png", "02-results-desktop.png", 1440),
    ("stage8_results_390.png", "03-results-mobile.png", 390),
    ("stage8_timeout.png", "04-timeout.png", 1440),
]
LINK_DOCS = [
    "README.md", "CONTRIBUTING.md", "SECURITY.md", "docs/architecture.md",
    "docs/methodology.md", "docs/experiment.md", "docs/design-system.md",
    "docs/RELEASE_NOTES_v0.1.0.md", "docs/STAGE10_RELEASE.md",
    "docs/evidence/README.md", "docs/screenshots/README.md",
]


def require(condition, message):
    if not condition:
        raise ValueError(message)


def digest(data):
    return hashlib.sha256(data).hexdigest()


def json_bytes(data):
    return (json.dumps(data, indent=2, ensure_ascii=False) + "\n").encode()


def png_info(raw, width):
    require(len(raw) > 1024 and raw[:8] == b"\x89PNG\r\n\x1a\n", "Invalid PNG signature or size")
    require(raw[8:16] == b"\x00\x00\x00\x0dIHDR", "Invalid PNG IHDR")
    w, h = struct.unpack(">II", raw[16:24])
    require(w == width and h >= 500, f"Unexpected screenshot dimensions: {w}×{h}, expected width {width}")
    return {"width_px": w, "height_px": h, "sha256": digest(raw), "bytes": len(raw)}


def browser_record(raw):
    evidence = json.loads(raw)
    require(evidence.get("result") == "PASS" and evidence.get("scope") == "actual Rust release; loopback-only DNS fixtures",
            "Missing successful real Stage 8 browser evidence")
    require(evidence.get("viewports_px") == [1440, 768, 390] and evidence.get("page_errors") == [],
            "Stage 8 viewport or page-error check did not pass")
    require(evidence.get("keyboard_plan_and_scan") is True and evidence.get("timeout_recovery") is True,
            "Missing keyboard/failure checks")
    require(re.fullmatch(r"[0-9a-f]{32}", evidence["report_id"]) is not None, "Invalid browser report ID")
    return evidence


def readme_block(manifest, rows):
    timestamp = datetime.fromisoformat(manifest["started_at_utc"]).astimezone(timezone.utc)
    date = timestamp.strftime("%Y-%m-%d %H:%M UTC")
    return (
        f"Captured **{date}** from network label **{manifest['network_label']}**. "
        "Two rounds, 48 planned logical jobs; the profile uses A/AAAA for "
        "example.com and iana.org.\n\n" + experiment.table(rows) +
        "\n\n[Full experiment summary](docs/evidence/public/summary.md) · "
        "[Raw reports, CSV and manifest](docs/evidence/README.md)"
    )


def extract_block(text):
    require(text.count(BEGIN) == text.count(END) == 1, "README experiment markers missing or duplicated")
    start = text.index(BEGIN) + len(BEGIN)
    stop = text.index(END)
    require(start < stop, "README experiment markers out of order")
    return start, stop, text[start:stop].strip()


def collect_gallery():
    evidence_raw = (ROOT / "reports/stage8_browser_evidence.json").read_bytes()
    evidence = browser_record(evidence_raw)
    files = {GALLERY / "browser-evidence.json": evidence_raw}
    entries = []
    for source, dest, width in SHOTS:
        raw = (ROOT / "reports" / source).read_bytes()
        entries.append({"file": dest, **png_info(raw, width)})
        files[GALLERY / dest] = raw
    manifest = {
        "schema_version": 1, "scope": "actual browser; Rust loopback fixture",
        "qa_timestamp_utc": evidence["timestamp_utc"], "qa_source_head": evidence["source_head"],
        "report_id": evidence["report_id"], "browser_evidence_sha256": digest(evidence_raw),
        "images": entries,
    }
    files[GALLERY / "gallery-manifest.json"] = json_bytes(manifest)
    return files


def cmd_output(args):
    return subprocess.check_output(args, cwd=ROOT, text=True).strip()


def ensure_safe_target(dest):
    require(dest.is_relative_to(ROOT), f"Destination outside repository: {dest}")
    for parent in dest.parents:
        if parent == ROOT:
            break
        require(not parent.is_symlink() and (not parent.exists() or parent.is_dir()), f"Invalid parent: {parent}")
    require(not dest.is_symlink() and (not dest.exists() or dest.is_file()), f"Invalid target: {dest}")


def prepare(source):
    # First read and validate all inputs. No DNS calls or browser renders here.
    manifest, rows = experiment.verify(source, "public")
    files = {}
    for name, expected in manifest["sha256"].items():
        raw = (source / name).read_bytes()
        require(digest(raw) == expected, f"Source changed while copying: {name}")
        files[PUBLIC / name] = raw
    raw_manifest = (source / "manifest.json").read_bytes()
    require(json.loads(raw_manifest) == manifest, "Source manifest changed while copying")
    files[PUBLIC / "manifest.json"] = raw_manifest
    files.update(collect_gallery())

    playwright = version("playwright")
    require(re.fullmatch(r"\d+\.\d+\.\d+(?:[a-z]+\d+)?", playwright) is not None,
            "Unexpected Playwright version; use your working Stage 8 Python environment")
    files[ROOT / "requirements-qa.txt"] = f"playwright=={playwright}\n".encode()
    environment = {
        "rustc": cmd_output(["rustc", "--version"]),
        "cargo": cmd_output(["cargo", "--version"]),
        "python": sys.version.split()[0],
        "playwright": playwright,
        "qa_profile": "Linux/WSL local, loopback DNS automation",
        "preparation_head": cmd_output(["git", "rev-parse", "HEAD"]),
    }
    env_path = ROOT / "docs/evidence/release-environment.json"
    if env_path.exists():
        # Preserve the original recorded environment on identical reruns.
        existing = json.loads(env_path.read_bytes())
        require(existing.get("playwright") == playwright, "Existing release environment has a different Playwright version")
        files[env_path] = env_path.read_bytes()
    else:
        files[env_path] = json_bytes(environment)

    readme = ROOT / "README.md"
    ensure_safe_target(readme)
    text = readme.read_text()
    start, stop, old = extract_block(text)
    block = readme_block(manifest, rows)
    require(old in (PLACEHOLDER, block), "README experiment block differs; review before replacing it")
    updated_readme = text[:start] + "\n" + block + "\n" + text[stop:]

    # Refuse any conflicting generated file before the first write.
    for dest, data in files.items():
        ensure_safe_target(dest)
        require(not dest.exists() or dest.read_bytes() == data,
                f"Conflicting generated file {dest.relative_to(ROOT)}; review instead of overwriting")
    for dest, data in files.items():
        dest.parent.mkdir(parents=True, exist_ok=True)
        if not dest.exists():
            dest.write_bytes(data)
            print(f"ADD {dest.relative_to(ROOT)}")
    if text != updated_readme:
        readme.write_text(updated_readme, encoding="utf-8")
    verify_release()
    print("RELEASE ASSETS PREPARED. Review the exact evidence and screenshots before Git publication.")


def verify_links():
    for relative in LINK_DOCS:
        path = ROOT / relative
        text = path.read_text()
        for target in re.findall(r"\]\(([^)\s]+)\)", text):
            if target.startswith(("#", "http://", "https://", "mailto:")):
                continue
            local = target.split("#", 1)[0]
            dest = (path.parent / local).resolve()
            require(dest.is_relative_to(ROOT) and dest.exists(), f"Broken local link in {relative}: {target}")


def verify_release():
    manifest, rows = experiment.verify(PUBLIC, "public")
    text = (ROOT / "README.md").read_text()
    _, _, block = extract_block(text)
    require(block == readme_block(manifest, rows), "README table/date differ from verified public evidence")

    raw = (GALLERY / "browser-evidence.json").read_bytes()
    evidence = browser_record(raw)
    gallery = json.loads((GALLERY / "gallery-manifest.json").read_bytes())
    require(gallery["schema_version"] == 1 and gallery["scope"] == "actual browser; Rust loopback fixture",
            "Wrong gallery provenance")
    require(gallery["browser_evidence_sha256"] == digest(raw) and
            gallery["report_id"] == evidence["report_id"] and
            gallery["qa_source_head"] == evidence["source_head"] and
            gallery["qa_timestamp_utc"] == evidence["timestamp_utc"], "Gallery evidence mismatch")
    expected = []
    for _, name, width in SHOTS:
        expected.append({"file": name, **png_info((GALLERY / name).read_bytes(), width)})
    require(gallery["images"] == expected, "Screenshot hash or dimensions mismatch")
    require(not (PUBLIC / "server.log").exists(), "Process log must stay local")
    environment = json.loads((ROOT / "docs/evidence/release-environment.json").read_bytes())
    require((ROOT / "requirements-qa.txt").read_text() == f"playwright=={environment['playwright']}\n",
            "QA dependency pin differs from preparation environment")
    verify_links()
    print("PASS: verified public capture, README metrics, screenshot checksums, QA dependency pin and local links")


def main():
    parser = ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="command", required=True)
    generation = sub.add_parser("prepare")
    generation.add_argument("bundle", type=Path)
    sub.add_parser("verify")
    args = parser.parse_args()
    if args.command == "prepare":
        prepare(args.bundle.resolve())
    else:
        verify_release()


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, KeyError, TypeError, subprocess.CalledProcessError) as error:
        print(f"RELEASE ERROR: {error}", file=sys.stderr)
        sys.exit(1)
