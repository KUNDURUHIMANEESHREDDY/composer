# Approval Decision Record — isolated-workspace

Capability id: isolated-workspace
Capability name: Isolated Workspace (Safe Execution & Rollback)
Plan id: kaldrax-composed-build
Task id: t5
Wave: 4
Discovery report: docs/plan/kaldrax-composed-build/wave3-discovery/07-isolated-workspace.md
Decision model: model advisory only; explicit owner authorization required

## Decision

APPROVED-pending-owner (decision_pending_owner)

Owner authorization is REQUIRED before acquisition. This record is advisory; no acquisition or integration may proceed without an explicit owner decision recorded in the owner-attestation schema below.

## Grounds

Interface fit: Satisfied. docker-py exposes `DockerClient.from_env()`/`DockerClient(base_url, ...)`, `client.containers.run(image, command, ..., detach, remove, network, mem_limit, cpu_period, ...)`, `client.containers.get/list/start/stop/remove/logs/exec_run`, `client.images.build/get/pull/remove`, `client.networks.create`, `client.volumes.create`, and error types `DockerException`/`APIError`/`NotFound`/`BuildError`. These satisfy the Kaldrax `workspace.create/verify/rollback/deploy/get_status` interface via Kaldrax adapters: create -> containers.run with isolated network/remove (Kaldrax-layer assigns workspace_id/snapshot_id); verify -> run verification command in container, compare outputs to contract (Kaldrax-layer contract logic); rollback -> stop/restart from snapshot image (Kaldrax-layer snapshot management); deploy -> gated by verification passed + owner authorization (Kaldrax-layer authorization); get_status -> container status + Kaldrax-layer verified flag. Snapshot/rollback and ownership gating are Kaldrax-layer, not supplied by docker-py.

License compatibility: Satisfied. Apache License 2.0 (LICENSE at repo root; pyproject `license = "Apache-2.0"`). Permissive, OSI-approved. No restrictive or non-OSI license detected.

Dependency closure: Satisfied. Direct deps: requests >=2.26.0, urllib3 >=1.26.0, pywin32>=304 (Windows named-pipe/SSPI support). requires-python >=3.8. Optional: paramiko>=2.4.3 (SSH), websocket-client>=1.3.0 (attach) — not required. All are standard Python packages; no unacceptable infrastructure detected.

Isolation requirements: Satisfied with conditions. docker-py is a Docker Engine API client; requires a Docker daemon (Docker Desktop on Windows) to operate. Container isolation via `containers.run` with detach, remove, network control, resource limits — fits Kaldrax isolation_level="container". Image pulls require network; running local images works offline. Kaldrax "network-disabled runner" means image pulls pre-cached; container execution itself is local. Process/VM isolation levels are Kaldrax-layer (subprocess/VM providers). No build scripts executed during discovery.

Security implications: Moderate — requires owner review. Container execution introduces isolation boundary; containers must run with resource limits (mem_limit, cpu_period) and non-root where possible. docker-py raises DockerException/APIError on failures; Kaldrax adapter maps to workspace errors (fail-closed). Deploy gated by owner authorization + verification (Kaldrax-layer). Docker daemon itself is a host component — runner isolation and network-disabled execution must be enforced at the runner level, not by docker-py.

Clean-room / external-capability-first: Satisfied. docker-py is independently maintained (Docker Inc.), not kaldrax.git. No source or interface copied from kaldrax.git.

## Owner-attestation schema (fields referenced)

- scope: owner-authorized-development
- decision: authorize-isolated-development (pending explicit owner authorization)
- owner: pending-owner-authorization
- date: 2026-12-20
- reviews_sha256: pending-owner-supplied (no reviews JSON supplied by model; owner must provide exact reviewed source/closure evidence and compute digest via Get-FileHash -Algorithm SHA256)
- evidence: bounded text — model advisory review of wave3-discovery/07-isolated-workspace.md; read-only source inspection; license Apache-2.0; dependency closure satisfied; Docker daemon requirement and network-disabled runner conditions noted; no build scripts executed
- cache_sha256: pending-owner-supplied (owner must supply reviewed cache root and compute via cache_digest)

## Blocked-capability remediation path

Not applicable — capability is not blocked. If the owner elects to BLOCK isolated-workspace, no kaldrax.git fallback is permitted as a capability source (clean-room constraint); the owner must either approve an alternative external container/isolation provider or document a Kaldrax-authored process/VM isolation layer. Remediation path: re-run discovery for an alternative external capability, then re-enter the approval gate. Docker daemon availability and pre-cached images remain integration prerequisites regardless of owner decision.

## Record status

decision_pending_owner — awaiting explicit owner authorization before acquisition.
