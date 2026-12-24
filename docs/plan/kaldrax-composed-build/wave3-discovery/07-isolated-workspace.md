# Discovery Report — isolated-workspace

Capability id: isolated-workspace
Capability name: Isolated Workspace (Safe Execution & Rollback)
Plan id: kaldrax-composed-build
Task id: t4
Wave: 3
Status: suitable candidate found
Discovery mode: read-only (no upstream build scripts executed)

## Candidate repository
- URL: https://github.com/docker/docker-py
- Exact commit SHA: 5eb575b01de0dee1e72294b4f70e02056eef331c (HEAD, depth-1 clone)
- Source inspected: yes (README.md, LICENSE, pyproject.toml, docker/, tests/, scripts/)
- Build scripts executed: no

## Relevant source modules
docker/docker/:
- docker/client.py — `DockerClient` (from_env, containers, images, networks, volumes, etc.)
- docker/api/client.py — `APIClient` (low-level Docker Engine API client)
- docker/models/containers.py — `ContainerCollection` (create, run, start, stop, remove, logs, exec)
- docker/models/images.py — `ImageCollection` (build, pull, push, remove, tag)
- docker/models/networks.py — `NetworkCollection`
- docker/models/volumes.py — `VolumeCollection`
- docker/models/services.py, docker/models/swarm.py — swarm/service models
- docker/models/configs.py — `ConfigCollection`
- docker/models/nodes.py — `NodeCollection`
- docker/models/secrets.py — `SecretCollection`
- docker/models/plugins.py — `PluginCollection`
- docker/transport/ — transport adapters (unix socket, TCP, SSH)
- docker/auth.py — auth/credential store
- docker/errors.py — `DockerException`, `APIError`, `NotFound`, `BuildError`, etc.
- docker/constants.py — DEFAULT_TIMEOUT_SECONDS, DEFAULT_MAX_POOL_SIZE
- docker/tls.py — TLS config
- docker/context.py — `ContextAPI`
- docker/version.py — version

Tests:
- tests/unit/ — unit tests
- tests/integration/ — integration tests (require Docker daemon)
- tests/helpers.py, tests/Dockerfile, tests/Dockerfile-dind-certs, tests/Dockerfile-ssh-dind

## License
Apache License 2.0 (LICENSE at repo root; pyproject `license = "Apache-2.0"`)

## Dependency list
- requests >= 2.26.0
- urllib3 >= 1.26.0
- pywin32>=304; sys_platform == "win32" (Windows named-pipe/SSPI support)
requires-python: >=3.8
Optional: paramiko>=2.4.3 (SSH), websocket-client>=1.3.0 (attach)

## Compatibility assessment
- Platform: Windows native supported (pywin32 dependency for Windows; Docker Desktop on Windows; named-pipe transport)
- Language: Python 3.8+. Fits Python runtime requirement; callable from Rust via PyO3 or subprocess boundary.
- Runtime: client library for Docker Engine API; requires a Docker daemon (Docker Desktop on Windows) to operate. Container isolation requires Docker running; not usable without Docker daemon.
- Clean-room / external-capability-first: docker-py is independently maintained (Docker Inc.), not kaldrax.git. Interface is Docker Engine API client, not copied from kaldrax. Apache-2.0 license permits reuse.
- Container isolation: provides `containers.run(image, command, ...)` with detach, remove, network control, resource limits — fits Kaldrax isolation_level="container" (Docker).
- Offline: pulling images requires network; running local images works offline. Kaldrax "network-disabled runner" means image pulls pre-cached; container execution itself is local.
- Fail-closed: raises `DockerException`/`APIError` on failures; Kaldrax adapter maps to workspace errors.

Gap: docker-py is a Docker client, not a full `workspace.create/verify/rollback/deploy/get_status` system with contract verification and owner authorization. Kaldrax `workspace.*` interface must be implemented as Kaldrax adapters around docker-py (create → container run, verify → contract check against outputs, rollback → snapshot/restore, deploy → gated by owner authorization + verification). docker-py provides container lifecycle but not snapshot/rollback or ownership gating — those are Kaldrax-layer.

## Interface description (exposed APIs)
- `DockerClient.from_env(**kwargs)` — client from environment (DOCKER_HOST, etc.)
- `DockerClient(base_url, version, timeout, tls, ...)` — explicit client
- `client.containers.run(image, command, ..., detach, remove, network, mem_limit, cpu_period, ...) -> Container` — run container (isolation)
- `client.containers.get(id)`, `client.containers.list(...)`, `container.start()`, `container.stop()`, `container.remove()`, `container.logs()`, `container.exec_run(...)`
- `client.images.build(path, dockerfile, tag, ...)`, `client.images.get(name)`, `client.images.pull(repository)`, `client.images.remove(name)`
- `client.networks.create(...)`, `client.volumes.create(...)`
- `DockerException`, `APIError`, `NotFound`, `BuildError` — error types

Mapping to Kaldrax `workspace.*`:
- workspace.create(candidate, isolation_level) → docker-py containers.run with isolated network/remove (Kaldrax-layer assigns workspace_id, snapshot_id)
- workspace.verify(workspace_id, contract) → run verification command in container, compare outputs to contract (Kaldrax-layer contract logic)
- workspace.rollback(workspace_id, snapshot_id) → stop/restart from snapshot image (Kaldrax-layer snapshot management)
- workspace.deploy(...) → gated: only if verification passed + owner authorization (Kaldrax-layer authorization)
- workspace.get_status(workspace_id) → container status + Kaldrax-layer verified flag

## Test evidence (existing tests in candidate)
- tests/unit/ — unit tests (mocked Docker responses)
- tests/integration/ — integration tests (require live Docker daemon)
- tests/helpers.py — test helpers
- pytest.ini present
- tox.ini present
- No build executed during discovery.

No acceptance-level tests for the Kaldrax `workspace.*` interface exist in docker-py (expected: that interface is Kaldrax-authored glue).

## Selection rationale
- Requirement: isolated candidate workspace, safe file ops, controlled subprocess, verification, rollback, no unauthorized deployment; Docker isolation; Windows native.
- docker-py is the official Python Docker Engine API client (Docker Inc.), actively maintained, with full container/image/network/volume lifecycle, Windows support (pywin32), and fail-closed error types.
- Provides container isolation (isolation_level="container"); process/VM isolation levels are Kaldrax-layer (subprocess/VM providers).
- Apache-2.0 license (permissive). Python 3.8+. Windows-compatible.

## Compliance with clean-room / external-capability-first constraints
- Independent upstream: yes (Docker Inc.), not kaldrax.git.
- No source copied from kaldrax.git: confirmed.
- Interface not copied from kaldrax: docker-py exposes Docker API client; Kaldrax `workspace.*` interface is Kaldrax-authored.
- License recorded: Apache-2.0.
- No build scripts executed: confirmed.
- Builds in isolated/network-disabled runner: pure Python; image pulls require network (pre-cache images for offline runners); container execution local.

## Verdict: SUITABLE (with Kaldrax verification/rollback/authorization layer; requires Docker daemon)
