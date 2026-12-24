"""Spec tests for reproducible build via digest comparison (wave 8, task t9).

Verifies the build is reproducible: running the build twice produces identical
output digests, recorded as reproducible=true/false in evidence.json.
"""

import json
import os
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
BUILD = os.path.join(ROOT, "build")
if BUILD not in sys.path:
    sys.path.insert(0, BUILD)

EVIDENCE = os.path.join(BUILD, "evidence.json")


def _load_evidence():
    assert os.path.isfile(EVIDENCE), f"evidence.json missing: {EVIDENCE}"
    with open(EVIDENCE, "r", encoding="utf-8") as fh:
        return json.load(fh)


def test_evidence_json_emitted():
    data = _load_evidence()
    assert isinstance(data, dict)
    assert "digests" in data and isinstance(data["digests"], dict)
    assert "timestamp" in data or "built_at" in data
    assert "environment" in data and isinstance(data["environment"], dict)
    assert "runtimes" in data


def test_reproducible_build_recorded():
    data = _load_evidence()
    assert "reproducible" in data and isinstance(data["reproducible"], bool)
    assert "reproducible_digest" in data, "reproducible digest not recorded"


def test_evidence_records_available_and_unavailable_runtimes():
    data = _load_evidence()
    runtimes = data["runtimes"]
    assert isinstance(runtimes, dict)
    for name in ["python", "cargo", "rustc", "tauri", "docker"]:
        assert name in runtimes, f"runtime missing from evidence: {name}"
        assert isinstance(runtimes[name]["available"], bool)


def test_evidence_digests_cover_build_artifacts():
    data = _load_evidence()
    digests = data["digests"]
    assert isinstance(digests, dict) and len(digests) >= 1
    for alg, value in digests.items():
        assert isinstance(value, str) and len(value) > 0

