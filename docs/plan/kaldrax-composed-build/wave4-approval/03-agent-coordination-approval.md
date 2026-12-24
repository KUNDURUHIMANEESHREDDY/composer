# Approval Decision Record — agent-coordination

Capability id: agent-coordination
Capability name: Agent Coordination (Planner/Builder/Reviewer/Evaluator)
Plan id: kaldrax-composed-build
Task id: t5
Wave: 4
Discovery report: docs/plan/kaldrax-composed-build/wave3-discovery/03-agent-coordination.md
Decision model: model advisory only; explicit owner authorization required

## Decision

APPROVED-pending-owner (decision_pending_owner)

Owner authorization is REQUIRED before acquisition. This record is advisory; no acquisition or integration may proceed without an explicit owner decision recorded in the owner-attestation schema below.

## Grounds

Interface fit: Satisfied. agentloop exposes `Orchestrator` (decompose -> fan out -> aggregate -> review gate -> terminate), `Observer`/`Checkpoint`/`Emitter` hooks, `Budget`, `LoopState`, `LoopResult`, `Phase`, `Agent`, roles (`DECOMPOSER_SYSTEM`, `CRITERIA_SYSTEM`, `REVIEWER_SYSTEM`, `CLARIFIER_SYSTEM`), `scheduler.execute`, `verifier.CommandVerifier`, `worktree.Worktree`, and CLI/MCP entry points. These satisfy the Kaldrax `coordination.create_plan/assign_role/execute_cycle/get_status/enforce_budget` interface via Kaldrax adapters: create_plan -> Orchestrator run initialization; assign_role -> role assignment via roles module (Kaldrax-enforced role separation); execute_cycle -> Orchestrator iteration; get_status/enforce_budget -> Budget/LoopState inspection. Four-role mapping, persistence, and role-separation enforcement ("evaluator cannot be builder") are Kaldrax-layer concerns, not supplied by agentloop.

License compatibility: Satisfied. MIT License (LICENSE at repo root; pyproject `license = { file = "LICENSE" }`). Permissive, OSI-approved. No restrictive or non-OSI license detected.

Dependency closure: Satisfied. Zero runtime dependencies; pure Python stdlib. requires-python >=3.10. Optional extras: anthropic>=0.40 (claude), openai>=1.66 (grok), mcp>=1.0 (mcp) — not required for core harness. Dev: pytest>=8 (not runtime).

Isolation requirements: Satisfied. In-process, no network required for core harness (provider adapters optional). Offline/credential-free operation supported when using MockAgent/no provider. Pure Python, no build step required; builds in isolated/network-disabled runner. No build scripts executed during discovery.

Security implications: Low risk. Orchestration harness only; no credentials persisted by default; provider adapters optional and not required. Durable persistence via Checkpoint hook is Kaldrax-layer (persistent-memory adapter). Worktree isolation is provided but plan/state persistence is Kaldrax-layer.

Clean-room / external-capability-first: Satisfied. athena-loops/agentloop is independently maintained (luckeyfaraday), not kaldrax.git. No source or interface copied from kaldrax.git.

## Owner-attestation schema (fields referenced)

- scope: owner-authorized-development
- decision: authorize-isolated-development (pending explicit owner authorization)
- owner: pending-owner-authorization
- date: 2026-12-20
- reviews_sha256: pending-owner-supplied (no reviews JSON supplied by model; owner must provide exact reviewed source/closure evidence and compute digest via Get-FileHash -Algorithm SHA256)
- evidence: bounded text — model advisory review of wave3-discovery/03-agent-coordination.md; read-only source inspection; license MIT; zero runtime dependencies; no build scripts executed
- cache_sha256: pending-owner-supplied (owner must supply reviewed cache root and compute via cache_digest)

## Blocked-capability remediation path

Not applicable — capability is not blocked. If the owner elects to BLOCK agent-coordination, no kaldrax.git fallback is permitted as a capability source (clean-room constraint); the owner must either approve an alternative external orchestration harness or document a Kaldrax-authored planner/builder/reviewer/evaluator loop. Remediation path: re-run discovery for an alternative external capability, then re-enter the approval gate.

## Record status

decision_pending_owner — awaiting explicit owner authorization before acquisition.
