# Approval Decision Record — bounded-execution

Capability id: bounded-execution
Capability name: Bounded Execution Loop
Plan id: kaldrax-composed-build
Task id: t5
Wave: 4
Discovery report: docs/plan/kaldrax-composed-build/wave3-discovery/02-bounded-execution.md
Decision model: model advisory only; explicit owner authorization required

## Decision

APPROVED-pending-owner (decision_pending_owner)

Owner authorization is REQUIRED before acquisition. This record is advisory; no acquisition or integration may proceed without an explicit owner decision recorded in the owner-attestation schema below.

## Grounds

Interface fit: Satisfied. tenacity exposes `Retrying(stop, wait, retry, ...)`, `@retry` decorator, `stop_after_attempt(max_attempts)`, `stop_after_delay(max_delay)`, `wait_fixed`/`wait_exponential`/`wait_random_exponential`, `retry_if_exception_type`/`retry_if_result`, and `RetryCallState`. These satisfy the Kaldrax `execution.run(task, max_retries, budget, evaluator)` interface via a Kaldrax adapter: stop_after_attempt(max_retries+1) and stop_after_delay(budget_ms) provide hard-capped bounded retry; fail-closed semantics re-raise the last exception when stop is reached. Durable evidence store, separate evaluator verdict recording, and attempt-level output/error/feedback recording are Kaldrax-layer concerns (persistent-memory adapter), not supplied by tenacity.

License compatibility: Satisfied. Apache License 2.0 (LICENSE at repo root; pyproject `license = "Apache-2.0"`). Permissive, OSI-approved. No restrictive or non-OSI license detected.

Dependency closure: Satisfied. Zero runtime dependencies; pure Python standard library only. requires-python >=3.10. Optional: tornado>=6.0 (Tornado integration, not required). Test/dev deps (pytest, trio, ruff, mypy, sphinx, reno, poethepoet) not part of runtime closure.

Isolation requirements: Satisfied. In-process, synchronous/async, no network, no credentials. Offline/credential-free operation fully supported. Pure Python, no build step required; builds in isolated/network-disabled runner. No build scripts executed during discovery.

Security implications: Low risk. Stateless retry engine; no persistence, no network, no credentials. Durable run evidence must be stored by Kaldrax via persistent-memory adapter (Kaldrax concern). Fail-closed error re-raise on stop limit.

Clean-room / external-capability-first: Satisfied. tenacity is independently maintained (Julien Danjou), not kaldrax.git. No source or interface copied from kaldrax.git.

## Owner-attestation schema (fields referenced)

- scope: owner-authorized-development
- decision: authorize-isolated-development (pending explicit owner authorization)
- owner: pending-owner-authorization
- date: 2026-12-20
- reviews_sha256: pending-owner-supplied (no reviews JSON supplied by model; owner must provide exact reviewed source/closure evidence and compute digest via Get-FileHash -Algorithm SHA256)
- evidence: bounded text — model advisory review of wave3-discovery/02-bounded-execution.md; read-only source inspection; license Apache-2.0; zero runtime dependencies; no build scripts executed
- cache_sha256: pending-owner-supplied (owner must supply reviewed cache root and compute via cache_digest)

## Blocked-capability remediation path

Not applicable — capability is not blocked. If the owner elects to BLOCK bounded-execution, no kaldrax.git fallback is permitted as a capability source (clean-room constraint); the owner must either approve an alternative external bounded-retry library or document a Kaldrax-authored retry loop with hard-capped stop conditions. Remediation path: re-run discovery for an alternative external capability, then re-enter the approval gate.

## Record status

decision_pending_owner — awaiting explicit owner authorization before acquisition.
