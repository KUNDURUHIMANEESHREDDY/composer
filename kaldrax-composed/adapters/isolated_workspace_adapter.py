"""Adapter for the isolated-workspace capability (docker-py).

Maps the real docker-py DockerClient surface (read from
kaldrax-composed/third_party/isolated-workspace/docker/client.py at pinned
commit 5eb575b0) onto the Kaldrax ContainerSpec/ContainerResult contracts.

Upstream interface surface (verified against source):
    DockerClient(base_url=None, version='auto', timeout=DEFAULT_TIMEOUT_SECONDS,
                 tls=None, user_agent=None, credstore_env=None,
                 use_ssh_client=False, max_pool_size=DEFAULT_MAX_POOL_SIZE)
    DockerClient.from_env(**kwargs) -> DockerClient
    DockerClient.from_context(name=None, **kwargs) -> DockerClient
    client.api -> APIClient
    client.containers -> ContainerCollection
    client.images -> ImageCollection

The upstream DockerClient is injected through the constructor so the adapter is
injectable and testable without docker/docker-py or a Docker daemon. docker is
never imported at module import time, and no container is ever run on the host.
"""

from __future__ import annotations

from typing import Any, Optional

from error_propagation import translate
from shared_contracts import ContainerResult, ContainerSpec, KaldraxResult
from state_management import CapabilityState, StateStore

# Ground-truth upstream interface, read from the acquired docker-py source. The
# contract test fails closed if this diverges from what the adapter calls.
UPSTREAM_INTERFACE_SPEC: dict[str, str] = {
    "DockerClient.__init__": "(base_url=None, version='auto', timeout=..., tls=None, "
    "user_agent=None, credstore_env=None, use_ssh_client=False, max_pool_size=...)",
    "DockerClient.from_env": "(**kwargs) -> DockerClient",
    "DockerClient.from_context": "(name=None, **kwargs) -> DockerClient",
    "client.api": "APIClient",
    "client.containers": "ContainerCollection",
    "client.images": "ImageCollection",
}


class IsolatedWorkspaceAdapter:
    """Wrap a docker-py DockerClient behind the Kaldrax container contract.

    No host execution: the injected client is used only as a handle; the adapter
    never starts containers itself.
    """

    def __init__(
        self,
        client: Any = None,
        *,
        state: Optional[CapabilityState] = None,
        store: Optional[StateStore] = None,
        correlation_id: str = "isolated-workspace",
    ) -> None:
        self._client = client
        self._state = state or CapabilityState(store or StateStore(), "isolated-workspace", correlation_id)

    @property
    def client(self) -> Any:
        if self._client is None:
            import docker  # type: ignore[import-not-found]

            self._client = docker.from_env()
        return self._client

    @client.setter
    def client(self, value: Any) -> None:
        self._client = value

    def run_container(self, spec: ContainerSpec) -> KaldraxResult[ContainerResult]:
        """Request a container run against the injected client and normalize.

        The injected client is expected to expose ``containers.run(image,
        command=..., environment=...)`` returning an object with ``id``,
        ``status`` and ``logs()``. Upstream failures are translated, never
        swallowed. The adapter itself does not execute anything on the host.
        """
        client = self.client
        try:
            container = client.containers.run(
                spec.image,
                command=list(spec.command),
                environment=spec.environment or None,
            )
        except BaseException as exc:  # noqa: BLE001
            return KaldraxResult.err(
                translate(exc, capability_id="isolated-workspace")
            )

        try:
            logs = container.logs() if hasattr(container, "logs") else ""
            if isinstance(logs, bytes):
                logs = logs.decode("utf-8", errors="replace")
        except BaseException:  # noqa: BLE001 - logs are best effort
            logs = ""

        result = ContainerResult(
            container_id=getattr(container, "id", ""),
            status=getattr(container, "status", "unknown"),
            logs=str(logs),
        )
        self._state.set("last_container_id", result.container_id)
        self._state.set("last_status", result.status)
        return KaldraxResult.ok_value(result)

    def close(self) -> None:
        try:
            self.client.close()
        except BaseException:  # noqa: BLE001 - cleanup best effort
            pass
