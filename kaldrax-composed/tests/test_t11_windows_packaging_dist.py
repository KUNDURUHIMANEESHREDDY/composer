"""T11 acceptance: Windows build/packaging artifacts at dist/windows/.

Verifies build report, evidence.json copy, and packaging manifest exist under
dist/windows/. No host build scripts executed, no packages installed.
"""

import json
import os

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
WINDOWS = os.path.join(ROOT, "dist", "windows")
EVIDENCE_SRC = os.path.join(ROOT, "build", "evidence.json")


def test_windows_dir_exists():
    assert os.path.isdir(WINDOWS), f"missing: {WINDOWS}"


def test_windows_build_report():
    path = os.path.join(WINDOWS, "build-report.md")
    assert os.path.isfile(path), f"missing: {path}"
    text = open(path, "r", encoding="utf-8").read()
    assert "build" in text.lower()


def test_windows_evidence_json_copy():
    path = os.path.join(WINDOWS, "evidence.json")
    assert os.path.isfile(path), f"missing: {path}"
    assert os.path.isfile(EVIDENCE_SRC), "source build/evidence.json must exist"
    with open(path, "r", encoding="utf-8") as fh:
        copy_data = json.load(fh)
    with open(EVIDENCE_SRC, "r", encoding="utf-8") as fh:
        src_data = json.load(fh)
    assert copy_data.get("reproducible") == src_data.get("reproducible")
    assert copy_data.get("plan_id") == src_data.get("plan_id")


def test_windows_packaging_manifest():
    path = os.path.join(WINDOWS, "packaging-manifest.json")
    assert os.path.isfile(path), f"missing: {path}"
    data = json.loads(open(path, "r", encoding="utf-8").read())
    assert "package" in data or "contents" in data or "artifacts" in data
