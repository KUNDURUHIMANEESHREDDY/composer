"""Contract tests for the isolated-workspace (docker-py) adapter.

Failure modes covered:
  * DI: upstream DockerClient injected, never constructed.
  * Normalization: ContainerSpec -> client.containers.run; ContainerResult out.
  * Error propagation: docker failures translate to Kaldrax errors.
  * State management: container id/status recorded per run.
  * Interface contract: declared upstream surface == source-grounded spec
    (fail closed).
  * No host execution: the adapter never starts a container itself.
"""

from isolated_workspace_adapter import (
    ContainerResult,
    ContainerSpec,
    IsolatedWorkspaceAdapter,
    UPSTREAM_INTERFACE_SPEC,
)
from error_propagation import KaldraxError
from state_management import CapabilityState, StateStore

EXPECTED_SOURCE_SPEC = {
    "DockerClient.__init__": "(base_url=None, version='auto', timeout=..., tls=None, "
    "user_agent=None, credstore_env=None, use_ssh_client=False, max_pool_size=...)",
    "DockerClient.from_env": "(**kwargs) -> DockerClient",
    "DockerClient.from_context": "(name=None, **kwargs) -> DockerClient",
    "client.api": "APIClient",
    "client.containers": "ContainerCollection",
    "client.images": "ImageCollection",
}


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


def test_di_injects_upstream_client():
    client = _StubClient()
    adapter = IsolatedWorkspaceAdapter(client=client)
    assert adapter.client is client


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
    # Record that the adapter calls client.containers.run and does not run
    # anything itself.
    adapter = IsolatedWorkspaceAdapter(client=client)
    adapter.run_container(ContainerSpec(image="x", command=("echo", "hi")))
    assert len(client.containers.calls) == 1
    assert client.containers.calls[0][0] == "x"


def test_interface_contract_matches_source_spec():
    assert UPSTREAM_INTERFACE_SPEC == EXPECTED_SOURCE_SPEC
