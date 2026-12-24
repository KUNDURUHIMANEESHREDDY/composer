"""T11 acceptance: security report at dist/security-report.md.

Verifies the report exists, documents findings per component (license,
dependency risk, isolation status), runs a read-only dependency vulnerability
scan + secret scan on third_party/ before writing, and flags the litellm heavy
transitive footprint (boto3/huggingface-hub/tokenizers) and docker-py requiring
a Docker daemon. No simulated success.
"""

import json
import os

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
REPORT = os.path.join(ROOT, "dist", "security-report.md")
SCAN = os.path.join(ROOT, "dist", "security-scan.json")
THIRD_PARTY = os.path.join(ROOT, "third_party")

CAPABILITY_IDS = [
    "persistent-memory", "bounded-execution", "agent-coordination",
    "repository-intelligence", "provider-adapters", "local-cli",
    "isolated-workspace",
]


def _read(path):
    with open(path, "r", encoding="utf-8") as fh:
        return fh.read()


def test_security_report_exists():
    assert os.path.isfile(REPORT), f"missing: {REPORT}"


def test_security_scan_ran_before_report():
    assert os.path.isfile(SCAN), f"security scan must run before report: {SCAN}"
    data = json.loads(_read(SCAN))
    assert "components" in data or "findings" in data
    assert "secret_scan" in data or "secret_findings" in data


def test_report_documents_each_component():
    text = _read(REPORT)
    for cid in CAPABILITY_IDS:
        assert cid in text, f"report missing component {cid}"


def test_report_records_license_and_risk_and_isolation():
    text = _read(REPORT)
    assert "license" in text.lower()
    assert "dependency" in text.lower()
    assert "isolation" in text.lower()


def test_report_flags_litellm_heavy_transitive_footprint():
    text = _read(REPORT)
    assert "litellm" in text.lower()
    for pkg in ["boto3", "huggingface-hub", "tokenizers"]:
        assert pkg in text, f"report should flag {pkg}"


def test_report_flags_docker_py_requires_docker_daemon():
    text = _read(REPORT)
    assert "docker-py" in text.lower()
    assert "docker daemon" in text.lower()


def test_report_no_simulated_success():
    text = _read(REPORT)
    assert "simulated" not in text.lower()
    assert "production-ready" not in text.lower()
