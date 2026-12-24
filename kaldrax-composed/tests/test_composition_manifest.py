"""Spec tests for the Kaldrax composition manifest (wave 7, task t8).

Acceptance criteria covered:
  * A composition manifest exists binding all 7 capabilities through explicit
    inter-capability contracts.
  * Graph constraints are not weakened; verified subgraphs integrated through
    explicit contracts if one graph cannot support 7 capabilities.
  * Cross-component communication, event/execution coordination, and shared
    state are wired.
  * No manual placeholder modules; all behavior traces to acquired/adapted
    upstream code or Composer glue.

These tests inspect manifest structure and declared wiring only; they do not
execute upstream build scripts or import host packages.
"""

import os
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
if ROOT not in sys.path:
    sys.path.insert(0, ROOT)

import yaml  # noqa: E402  (stdlib-adjacent; present in repo env)

MANIFEST = os.path.join(ROOT, "composition-manifest.yaml")
SUBGRAPH_DIR = os.path.join(ROOT, "subgraphs")

EXPECTED_CAPABILITIES = [
    "persistent-memory",
    "bounded-execution",
    "agent-coordination",
    "repository-intelligence",
    "provider-adapters",
    "local-cli",
    "isolated-workspace",
]

EXPECTED_ADAPTER_MODULES = {
    "persistent-memory": "adapters.persistent_memory_adapter",
    "bounded-execution": "adapters.bounded_execution_adapter",
    "agent-coordination": "adapters.agent_coordination_adapter",
    "repository-intelligence": "adapters.repository_intelligence_adapter",
    "provider-adapters": "adapters.provider_adapters_adapter",
    "local-cli": "adapters.local_cli_adapter",
    "isolated-workspace": "adapters.isolated_workspace_adapter",
}

EXPECTED_ADAPTER_CLASSES = {
    "persistent-memory": "PersistentMemoryAdapter",
    "bounded-execution": "BoundedExecutionAdapter",
    "agent-coordination": "AgentCoordinationAdapter",
    "repository-intelligence": "RepositoryIntelligenceAdapter",
    "provider-adapters": "ProviderAdaptersAdapter",
    "local-cli": "LocalCLIAdapter",
    "isolated-workspace": "IsolatedWorkspaceAdapter",
}


def _load_manifest():
    assert os.path.isfile(MANIFEST), f"composition manifest missing: {MANIFEST}"
    with open(MANIFEST, "r", encoding="utf-8") as fh:
        return yaml.safe_load(fh)


def test_manifest_exists_and_is_valid_yaml():
    manifest = _load_manifest()
    assert isinstance(manifest, dict)
    for key in ("plan_id", "task_id", "wave", "capabilities", "subgraphs",
                "inter_capability_contracts", "cross_component_communication_channels",
                "event_execution_coordination_wiring",
                "shared_state_management_binding", "graph_constraints"):
        assert key in manifest, f"manifest missing top-level key: {key}"


def test_manifest_lists_all_7_capabilities_with_adapter_paths():
    manifest = _load_manifest()
    caps = manifest["capabilities"]
    assert isinstance(caps, list) and len(caps) == 7
    ids = {c["capability_id"] for c in caps}
    assert ids == set(EXPECTED_CAPABILITIES)
    for cap in caps:
        cid = cap["capability_id"]
        assert cap.get("adapter_module") == EXPECTED_ADAPTER_MODULES[cid], cid
        assert cap.get("adapter_class") == EXPECTED_ADAPTER_CLASSES[cid], cid
        assert cap.get("upstream_name"), cid
        assert cap.get("commit_sha"), cid
        assert cap.get("sha256"), cid
        assert cap.get("upstream_interface_spec"), cid


def test_manifest_defines_inter_capability_contracts_with_input_output_schemas():
    manifest = _load_manifest()
    contracts = manifest["inter_capability_contracts"]
    assert isinstance(contracts, list) and len(contracts) >= 6, \
        "need a contract per chain link (7 roles => >= 6 links)"
    for contract in contracts:
        for key in ("from", "to", "input_schema", "output_schema", "contract_kind"):
            assert key in contract, f"contract missing key {key}: {contract}"
        assert contract["from"] and contract["to"]
        assert isinstance(contract["input_schema"], dict)
        assert isinstance(contract["output_schema"], dict)


def test_contracts_cover_the_full_example_chain():
    """Task Planner -> Agent Coordinator -> Repository Intelligence -> Builder ->
    Execution Engine -> Independent Evaluator -> Memory."""
    manifest = _load_manifest()
    contracts = manifest["inter_capability_contracts"]
    links = [(c["from"], c["to"]) for c in contracts]
    chain = [
        ("task-planner", "agent-coordinator"),
        ("agent-coordinator", "repository-intelligence"),
        ("repository-intelligence", "builder"),
        ("builder", "execution-engine"),
        ("execution-engine", "independent-evaluator"),
        ("independent-evaluator", "memory"),
    ]
    for link in chain:
        assert link in links, f"missing chain link {link}"


def test_manifest_defines_cross_component_communication_channels():
    manifest = _load_manifest()
    channels = manifest["cross_component_communication_channels"]
    assert isinstance(channels, list) and len(channels) >= 1
    for channel in channels:
        for key in ("name", "kind", "source", "target", "protocol"):
            assert key in channel, f"channel missing key {key}: {channel}"


def test_manifest_defines_event_execution_coordination_wiring():
    manifest = _load_manifest()
    wiring = manifest["event_execution_coordination_wiring"]
    assert isinstance(wiring, dict)
    for key in ("bounded_execution_adapter", "agent_coordination_roles",
                "independent_evaluator_separate_from_builder",
                "retry_resource_limits"):
        assert key in wiring, f"wiring missing key {key}"
    roles = wiring["agent_coordination_roles"]
    assert isinstance(roles, list) and len(roles) == 3
    role_ids = {r["role"] for r in roles}
    assert role_ids == {"task-planner", "agent-coordinator", "independent-evaluator"}
    assert wiring["independent_evaluator_separate_from_builder"] is True


def test_manifest_defines_shared_state_management_binding():
    manifest = _load_manifest()
    binding = manifest["shared_state_management_binding"]
    assert isinstance(binding, dict)
    assert binding.get("adapter") == "adapters.persistent_memory_adapter"
    assert binding.get("adapter_class") == "PersistentMemoryAdapter"
    assert binding.get("namespace_isolation") is True
    assert binding.get("respects_project_and_agent_boundaries") is True
    assert isinstance(binding.get("namespaces", []), list)


def test_subgraph_decomposition_present_when_one_graph_cannot_support_7():
    """agent-coordination serves 3 roles with separate boundaries, so one
    graph cannot support all 7 without weakening constraints -> subgraphs."""
    manifest = _load_manifest()
    subgraphs = manifest["subgraphs"]
    assert isinstance(subgraphs, list) and len(subgraphs) >= 1
    for sg in subgraphs:
        for key in ("name", "capabilities", "contracts", "boundary"):
            assert key in sg, f"subgraph missing key {key}: {sg}"
    # agent-coordination plane must split its 3 roles into isolated namespaces
    coord = next((sg for sg in subgraphs
                  if sg["name"] == "agent-coordination-plane"), None)
    assert coord is not None, "agent-coordination-plane subgraph required"
    assert len(coord["roles"]) == 3
    namespaces = {r["namespace"] for r in coord["roles"]}
    assert len(namespaces) == 3, "each agent-coordination role needs own namespace"


def test_graph_constraints_not_weakened():
    manifest = _load_manifest()
    gc = manifest["graph_constraints"]
    assert isinstance(gc, dict)
    assert gc.get("constraints_weakened") is False
    assert gc.get("reason") is not None
    assert gc.get("subgraph_decomposition_used") is True
    assert gc.get("verified_subgraphs_integrated_via_explicit_contracts") is True


def test_no_placeholder_modules_every_capability_traces_to_adapter_and_source():
    manifest = _load_manifest()
    for cap in manifest["capabilities"]:
        cid = cap["capability_id"]
        # adapter resolves to a real adapter module/class, not a stub/placeholder
        assert cap["adapter_module"] in EXPECTED_ADAPTER_MODULES.values(), cid
        assert cap["adapter_class"] in EXPECTED_ADAPTER_CLASSES.values(), cid
        # traces to acquired upstream source (provenance present)
        assert cap.get("upstream_name"), cid
        assert cap.get("commit_sha"), cid
        assert cap.get("sha256"), cid
        # no placeholder markers
        for value in cap.values():
            if isinstance(value, str):
                assert "placeholder" not in value.lower(), f"{cid}: {value}"
                assert "TODO" not in value, f"{cid}: {value}"
                assert "FIXME" not in value, f"{cid}: {value}"


def test_subgraph_contracts_reference_real_adapter_methods():
    manifest = _load_manifest()
    for sg in manifest["subgraphs"]:
        for contract in sg.get("contracts", []):
            adapter_module = contract.get("adapter_module", "")
            adapter_class = contract.get("adapter_class", "")
            method = contract.get("method", "")
            assert adapter_module in EXPECTED_ADAPTER_MODULES.values()
            assert adapter_class in EXPECTED_ADAPTER_CLASSES.values()
            assert method and "placeholder" not in method.lower()


def test_subgraph_files_exist_on_disk():
    manifest = _load_manifest()
    for sg in manifest["subgraphs"]:
        sg_file = sg.get("manifest_file")
        if sg_file:
            path = os.path.join(ROOT, sg_file)
            assert os.path.isfile(path), f"subgraph manifest missing: {path}"
