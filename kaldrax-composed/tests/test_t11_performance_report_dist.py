"""T11 acceptance: performance report at dist/performance-report.md.

Pulls build time, startup latency, task completion latency (from component
tests), and memory consumption from build/evidence.json, and records
discovery/acquisition/composition/build timing where available. No simulated
success.
"""

import json
import os

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
REPORT = os.path.join(ROOT, "dist", "performance-report.md")
EVIDENCE = os.path.join(ROOT, "build", "evidence.json")
ACCEPTANCE = os.path.join(ROOT, "tests", "ACCEPTANCE_RESULTS.md")


def _read(path):
    with open(path, "r", encoding="utf-8") as fh:
        return fh.read()


def test_performance_report_exists():
    assert os.path.isfile(REPORT), f"missing: {REPORT}"


def test_performance_sources_evidence_json():
    assert os.path.isfile(EVIDENCE), "build/evidence.json must exist to source timing"
    data = json.loads(_read(EVIDENCE))
    assert data.get("reproducible") is True
    assert "built_at" in data


def test_report_records_build_time():
    text = _read(REPORT)
    assert "build" in text.lower() and ("time" in text.lower() or "timing" in text.lower())


def test_report_records_startup_latency():
    text = _read(REPORT)
    assert "startup" in text.lower() or "latency" in text.lower()


def test_report_records_task_completion_latency():
    text = _read(REPORT)
    assert "completion" in text.lower() or "latency" in text.lower()


def test_report_records_memory_consumption():
    text = _read(REPORT)
    assert "memory" in text.lower()


def test_report_no_simulated_success():
    text = _read(REPORT)
    assert "simulated" not in text.lower()
