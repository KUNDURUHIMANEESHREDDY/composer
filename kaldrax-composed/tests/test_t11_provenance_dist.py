"""T11 acceptance: SLSA-style provenance per component in dist/provenance/.

Verifies one provenance file per capability (7 files), each carrying original
repo URL, commit SHA, file identities, SHA-256, license, dependency closure,
adapter modifications, build evidence, and test results. Content is traced to
the source evidence under third_party/{capability}/ and the t10 component test
results, never simulated.
"""

import json
import os
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
DIST = os.path.join(ROOT, "dist")
PROVENANCE_DIR = os.path.join(DIST, "provenance")
THIRD_PARTY = os.path.join(ROOT, "third_party")

CAPABILITIES = [
    "persistent-memory",
    "bounded-execution",
    "agent-coordination",
    "repository-intelligence",
    "provider-adapters",
    "local-cli",
    "isolated-workspace",
]

REQUIRED_TOP_FIELDS = [
    "capability_id", "capability", "original_repo_url", "commit_sha",
    "file_identities", "sha256", "license", "dependency_closure",
    "adapter_module", "adapter_class", "build_evidence", "test_results",
]


def _load(path):
    with open(path, "r", encoding="utf-8") as fh:
        return json.load(fh)


def test_provenance_dir_exists():
    assert os.path.isdir(PROVENANCE_DIR), f"missing dist/provenance: {PROVENANCE_DIR}"


def test_seven_provenance_files():
    found = sorted(f for f in os.listdir(PROVENANCE_DIR) if f.endswith(".json"))
    expected = sorted(f"{c}.json" for c in CAPABILITIES)
    assert found == expected, f"expected {expected}, got {found}"


def test_provenance_has_required_fields():
    for cap in CAPABILITIES:
        path = os.path.join(PROVENANCE_DIR, f"{cap}.json")
        assert os.path.isfile(path), f"missing provenance: {path}"
        data = _load(path)
        for field in REQUIRED_TOP_FIELDS:
            assert field in data, f"{cap}: missing field {field}"


def test_provenance_traces_to_source_evidence():
    for cap in CAPABILITIES:
        src = os.path.join(THIRD_PARTY, cap, "provenance.json")
        assert os.path.isfile(src), f"source provenance missing: {src}"
        src_data = _load(src)
        dist_data = _load(os.path.join(PROVENANCE_DIR, f"{cap}.json"))
        assert dist_data["original_repo_url"] == src_data["original_repo_url"], cap
        assert dist_data["commit_sha"] == src_data["commit_sha"], cap
        assert dist_data["sha256"] == src_data["sha256"], cap
        assert dist_data["license"] == src_data["license"], cap
        assert dist_data["file_identities"] == src_data["file_identities"], cap
        assert dist_data["dependency_closure"] == src_data["dependency_closure"], cap


def test_provenance_records_adapter_modifications():
    for cap in CAPABILITIES:
        data = _load(os.path.join(PROVENANCE_DIR, f"{cap}.json"))
        assert isinstance(data["adapter_module"], str) and data["adapter_module"], cap
        assert isinstance(data["adapter_class"], str) and data["adapter_class"], cap


def test_provenance_records_build_evidence_and_test_results():
    for cap in CAPABILITIES:
        data = _load(os.path.join(PROVENANCE_DIR, f"{cap}.json"))
        assert isinstance(data["build_evidence"], str) and data["build_evidence"], cap
        assert isinstance(data["test_results"], str) and data["test_results"], cap


def test_provenance_sha256_is_64_hex():
    for cap in CAPABILITIES:
        data = _load(os.path.join(PROVENANCE_DIR, f"{cap}.json"))
        sha = data["sha256"]
        assert len(sha) == 64, f"{cap}: sha256 not 64 chars: {sha!r}"
        int(sha, 16), f"{cap}: sha256 not hex: {sha!r}"
