"""T11 acceptance: composition manifest at dist/composition-manifest.json.

Consolidates the wave-7 kaldrax-composed/composition-manifest.yaml into JSON
form under dist/. Verifies all 7 capabilities, inter-capability contracts,
communication channels, subgraph decomposition, and graph constraints are
preserved.
"""

import json
import os

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
MANIFEST = os.path.join(ROOT, "dist", "composition-manifest.json")
SOURCE_YAML = os.path.join(ROOT, "composition-manifest.yaml")

CAPABILITY_IDS = [
    "persistent-memory", "bounded-execution", "agent-coordination",
    "repository-intelligence", "provider-adapters", "local-cli",
    "isolated-workspace",
]


def _load(path):
    with open(path, "r", encoding="utf-8") as fh:
        return json.load(fh)


def test_composition_manifest_exists():
    assert os.path.isfile(MANIFEST), f"missing: {MANIFEST}"


def test_manifest_has_schema_and_plan():
    data = _load(MANIFEST)
    assert data.get("schema_version") == 1
    assert data.get("plan_id") == "kaldrax-composed-build"


def test_manifest_binds_all_seven_capabilities():
    data = _load(MANIFEST)
    caps = data["capabilities"]
    assert len(caps) == 7, f"expected 7 capabilities, got {len(caps)}"
    ids = [c["capability_id"] for c in caps]
    for cid in CAPABILITY_IDS:
        assert cid in ids, f"missing capability {cid}"


def test_manifest_capability_fields_preserved():
    data = _load(MANIFEST)
    for cap in data["capabilities"]:
        for field in ["capability_id", "upstream_repo", "commit_sha",
                      "license", "sha256", "adapter_module", "adapter_class",
                      "role"]:
            assert field in cap, f"{cap.get('capability_id')}: missing {field}"


def test_manifest_inter_capability_contracts_preserved():
    data = _load(MANIFEST)
    contracts = data["inter_capability_contracts"]
    assert isinstance(contracts, list) and len(contracts) >= 6
    for contract in contracts:
        for field in ["from", "to", "from_method", "to_method",
                      "input_schema", "output_schema"]:
            assert field in contract, f"contract missing {field}"


def test_manifest_communication_channels_preserved():
    data = _load(MANIFEST)
    channels = data["cross_component_communication_channels"]
    assert isinstance(channels, list) and len(channels) >= 6


def test_manifest_subgraph_decomposition():
    data = _load(MANIFEST)
    subgraphs = data["subgraphs"]
    assert isinstance(subgraphs, list) and len(subgraphs) == 4
    gc = data["graph_constraints"]
    assert gc["constraints_weakened"] is False
    assert gc["all_7_capabilities_bound"] is True
    assert gc["subgraph_decomposition_used"] is True
    assert gc["verified_subgraphs_integrated_via_explicit_contracts"] is True
    assert gc["placeholder_modules_found"] is False
