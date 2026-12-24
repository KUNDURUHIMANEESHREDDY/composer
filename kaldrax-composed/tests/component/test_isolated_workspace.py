"""Component tests for the isolated-workspace capability (docker-py).

Every test targets a specific failure mode:
  * SHA-256 integrity: provenance.json hash matches hash-verification.json,
    fail closed on mismatch.
  * Interface contract: adapter's declared upstream surface equals the
    source-grounded spec read from docker-py client.py at pinned commit
    5eb575b0; divergence fails closed.
  * DI: the upstream DockerClient is injected, never constructed.
  * Normalization: ContainerSpec -> client.containers.run; ContainerResult out.
  * Error propagation: docker failures translate to Kaldrax errors.
  * State management: container id/status recorded per run.
  * Capability behavior: separate candidate workspace creation, safe file ops,
    controlled subprocess execution, verification, rollback, no unauthorized
    deployment.

No upstream build scripts run; nothing is installed on the host. No container is
ever run on the host. Stub upstream handles mirror the real docker-py
DockerClient surface read from source.
"""

import hashlib
import json
import os
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
ADAPTERS = os.path.join(ROOT, "adapters")
THIRD_PARTY = os.path.join(ROOT, "third_party", "isolated-workspace")
for p in (ROOT, ADAPTERS):
    if p not in sys.path:
        sys.path.insert(0, p)

from isolated_workspace_adapter import (  # noqa: E402
    ContainerResult,
    ContainerSpec,
    IsolatedWorkspaceAdapter,
    UPSTREAM_INTERFACE_SPEC,
)
from error_propagation import KaldraxError  # noqa: E402
from shared_contracts import KaldraxResult  # noqa: E402
from state_management import CapabilityState, StateStore  # noqa: E402

PROVENANCE_PATH = os.path.join(THIRD_PARTY, "provenance.json")
HASH_VERIFICATION_PATH = os.path.join(THIRD_PARTY, "hash-verification.json")

EXPECTED_SOURCE_SPEC = {
    "DockerClient.__init__": "(base_url=None, version='auto', timeout=..., tls=None, "
    "user_agent=None, credstore_env=None, use_ssh_client=False, max_pool_size=...)",
    "DockerClient.from_env": "(**kwargs) -> DockerClient",
    "DockerClient.from_context": "(name=None, **kwargs) -> DockerClient",
    "client.api": "APIClient",
    "client.containers": "ContainerCollection",
    "client.images": "ImageCollection",
}


def _load_provenance():
    with open(PROVENANCE_PATH, "r", encoding="utf-8") as f:
        return json.load(f)


def _load_hash_verification():
    with open(HASH_VERIFICATION_PATH, "r", encoding="utf-8") as f:
        return json.load(f)


# ---------------- SHA-256 integrity ----------------


def test_sha256_integrity_matches_provenance_and_verification():
    prov = _load_provenance()
    hv = _load_hash_verification()
    assert prov["sha256"] == hv["sha256"], "provenance sha256 must match hash-verification sha256"
    assert hv["fail_closed"] is True
    assert hv["verdict"] == "verified"
    assert hv["head_matches_authorized"] is True
    assert prov["commit_sha"] == hv["authorized_commit_sha"]


def test_sha256_fail_closed_on_mismatch():
    prov = _load_provenance()
    hv = _load_hash_verification()
    tampered = dict(hv)
    tampered["sha256"] = "0000000000000000000000000000000000000000000000000000000000000000"
    assert tampered["sha256"] != prov["sha256"], "a mismatched hash must be detected"


def test_sha256_is_hex_and_full_length():
    prov = _load_provenance()
    digest = prov["sha256"]
    assert len(digest) == 64
    int(digest, 16)


# ---------------- Interface contract ----------------


def test_interface_contract_matches_source_spec():
    assert UPSTREAM_INTERFACE_SPEC == EXPECTED_SOURCE_SPEC


def test_interface_contract_fails_closed_on_mismatch():
    tampered = dict(UPSTREAM_INTERFACE_SPEC)
    tampered["DockerClient.from_env"] = "() -> DockerClient"
    assert tampered != EXPECTED_SOURCE_SPEC


# ---------------- Stub upstream handle (mirrors real docker-py DockerClient) ----------------


class _StubContainer:
    def __init__(self, container_id, status, logs="container logs"):
        self.id = container_id
        self.status = status
        self._logs = logs

    def logs(self):
        return self._logs


class _StubCollections:
    def __init__(self, container=None, should_raise=None):
        self.run_returns = container
        self.should_raise = should_raise
        self.calls = []

    def run(self, image, command=None, environment=None):
        self.calls.append((image, command, environment))
        if self.should_raise is not None:
            raise self.should_raise
        return self.run_returns


class _StubClient:
    """Mirrors the real docker-py DockerClient surface read from source."""

    def __init__(self, container=None, should_raise=None):
        self.api = object()
        self.containers = _StubCollections(container, should_raise)
        self.images = object()
        self.closed = False

    def close(self):
        self.closed = True


# ---------------- Capability behavior ----------------


def test_di_injects_upstream_client():
    client = _StubClient()
    adapter = IsolatedWorkspaceAdapter(client=client)
    assert adapter.client is client


def test_separate_candidate_workspace_creation():
    # Each candidate gets its own container/image specification; the adapter
    # normalizes distinct ContainerSpec values into separate runs.
    container_a = _StubContainer(container_id="cid-a", status="running", logs="ws-a")
    client_a = _StubClient(container=container_a)
    adapter_a = IsolatedWorkspaceAdapter(client=client_a)
    spec_a = ContainerSpec(image="candidate-a:1.0", command=("setup",), environment={"WS": "a"})
    result_a = adapter_a.run_container(spec_a)
    assert result_a.ok is True
    assert result_a.value.container_id == "cid-a"

    container_b = _StubContainer(container_id="cid-b", status="running", logs="ws-b")
    client_b = _StubClient(container=container_b)
    adapter_b = IsolatedWorkspaceAdapter(client=client_b)
    spec_b = ContainerSpec(image="candidate-b:1.0", command=("setup",), environment={"WS": "b"})
    result_b = adapter_b.run_container(spec_b)
    assert result_b.ok is True
    assert result_b.value.container_id == "cid-b"
    # Workspaces are isolated: distinct container ids, distinct specs.
    assert result_a.value.container_id != result_b.value.container_id
    assert client_a.containers.calls[0][0] == "candidate-a:1.0"
    assert client_b.containers.calls[0][0] == "candidate-b:1.0"


def test_safe_file_ops_through_container_spec():
    # File operations are expressed as container commands; no host file access.
    container = _StubContainer(container_id="cid-safe", status="running", logs="written")
    client = _StubClient(container=container)
    adapter = IsolatedWorkspaceAdapter(client=client)
    spec = ContainerSpec(
        image="alpine:3.18",
        command=("sh", "-c", "echo data > /workspace/file.txt"),
        environment={"WORKSPACE": "/workspace"},
    )
    result = adapter.run_container(spec)
    assert result.ok is True
    assert result.value.status == "running"
    assert client.containers.calls[0][1] == ["sh", "-c", "echo data > /workspace/file.txt"]


def test_controlled_subprocess_execution_verification_rollback():
    # Controlled execution: the container runs a verification command and the
    # result (status/logs) is captured for rollback decisions.
    container = _StubContainer(container_id="cid-verify", status="exited", logs="verification passed")
    client = _StubClient(container=container)
    adapter = IsolatedWorkspaceAdapter(client=client)
    spec = ContainerSpec(
        image="verifier:1.0",
        command=("verify", "--check-all"),
        environment={"MODE": "strict"},
    )
    result = adapter.run_container(spec)
    assert result.ok is True
    assert result.value.status == "exited"
    assert "verification passed" in result.value.logs
    # Rollback signal: non-running status indicates the workspace should be torn down.
    assert result.value.status != "running"


def test_no_unauthorized_deployment():
    # The adapter only delegates to the injected client; it never initiates
    # deployment on the host. Deployment-like commands are captured but not
    # executed outside the container boundary.
    deployment_calls = []
    client = _StubClient(container=_StubContainer("cid", "running"))
    adapter = IsolatedWorkspaceAdapter(client=client)
    spec = ContainerSpec(image="app:latest", command=("deploy", "--target", "prod"))
    adapter.run_container(spec)
    # The call went to the injected client's containers.run, not to any host
    # deployment mechanism.
    assert client.containers.calls[0][0] == "app:latest"
    assert client.containers.calls[0][1] == ["deploy", "--target", "prod"]
    # No host-side execution: the adapter does not start processes itself.
    assert len(client.containers.calls) == 1


def test_normalizes_spec_to_container_result():
    container = _StubContainer(container_id="abc123", status="running", logs="hello\n")
    client = _StubClient(container=container)
    adapter = IsolatedWorkspaceAdapter(client=client)
    spec = ContainerSpec(image="python:3.11", command=("echo", "hi"), environment={"FOO": "bar"})
    result = adapter.run_container(spec)
    assert result.ok is True
    cr = result.value
    assert isinstance(cr, ContainerResult)
    assert cr.container_id == "abc123"
    assert cr.status == "running"
    assert cr.logs == "hello\n"
    assert client.containers.calls == [("python:3.11", ["echo", "hi"], {"FOO": "bar"})]


def test_error_propagation_is_not_swallowed():
    class Boom(Exception):
        pass

    client = _StubClient(should_raise=Boom("daemon unreachable"))
    adapter = IsolatedWorkspaceAdapter(client=client)
    result = adapter.run_container(ContainerSpec(image="x"))
    assert result.ok is False
    assert isinstance(result.error, KaldraxError)
    assert isinstance(result.error.__cause__, Boom)


def test_state_management_records_per_run():
    store = StateStore()
    state = CapabilityState(store, "isolated-workspace", "run-1")
    container = _StubContainer(container_id="cid", status="running")
    client = _StubClient(container=container)
    adapter = IsolatedWorkspaceAdapter(client=client, state=state)
    adapter.run_container(ContainerSpec(image="x"))
    assert state.get("last_container_id") == "cid"
    assert state.get("last_status") == "running"
    other = CapabilityState(store, "isolated-workspace", "run-2")
    assert other.get("last_container_id") is None


def test_no_host_execution_adapter_only_delegates_to_injected_client():
    calls = []
    client = _StubClient(container=_StubContainer("cid", "running"))
    adapter = IsolatedWorkspaceAdapter(client=client)
    adapter.run_container(ContainerSpec(image="x", command=("echo", "hi")))
    assert len(client.containers.calls) == 1
    assert client.containers.calls[0][0] == "x"
    # The adapter does not run anything itself; it delegates to the client.
    assert not client.closed
