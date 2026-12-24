# Discovery Report — agent-coordination

Capability id: agent-coordination
Capability name: Agent Coordination (Planner/Builder/Reviewer/Evaluator)
Plan id: kaldrax-composed-build
Task id: t4
Wave: 3
Status: suitable candidate found
Discovery mode: read-only (no upstream build scripts executed)

## Candidate repository
- URL: https://github.com/luckeyfaraday/athena-loops
- Exact commit SHA: 1a32fb161c49607a9c6bbd2c5b67a25d08f5b4eb (HEAD, depth-1 clone)
- Source inspected: yes (README.md, LICENSE, pyproject.toml, agentloop/, tests/, docs/, examples/)
- Build scripts executed: no

## Relevant source modules
- agentloop/orchestrator.py — `Orchestrator` class (deterministic harness: decompose → fan out → aggregate → review gate → terminate); `Observer`, `Checkpoint`, `Emitter` hooks; `Budget`, `LoopState`, `LoopResult`, `Phase`
- agentloop/agent.py — `Agent` class, `AgentRequest`, `extract_json`; LLM/provider dispatch backend
- agentloop/roles.py — `DECOMPOSER_SYSTEM`, `CRITERIA_SYSTEM`, `REVIEWER_SYSTEM`, `CLARIFIER_SYSTEM`; `decompose_prompt`, `criteria_prompt`, `review_prompt`, `build_feedback`, `aggregate`, `clarify_prompt`, `reviewer_system`
- agentloop/runs.py — run lifecycle, `LoopResult`, `IterationTrace`
- agentloop/scheduler.py — `execute` (iteration loop with budget/termination guards)
- agentloop/verifier.py — `CommandVerifier`, `summarize_verification` (verification step)
- agentloop/worktree.py — isolated worktree management
- agentloop/types.py — `Budget`, `IterationTrace`, `LoopResult`, `LoopState`, `Phase`, `ReviewResult`, `Subgoal`, event constants
- agentloop/interaction.py — `AutoInteraction`, `Interaction`, `NeedInput`
- agentloop/cli.py — `agentloop` and `agentloop-mcp` CLI entry points
- agentloop/mcp_server.py — MCP server (Model Context Protocol)
- agentloop/adapters/ — provider adapters (MockAgent, Claude, Grok, MCP)

Tests:
- tests/test_orchestrator.py
- tests/test_runs.py
- tests/test_cli.py, test_cli_agent.py, test_cli_resolve.py
- tests/test_interaction.py
- tests/test_mcp_server.py
- tests/test_worktree.py
- tests/test_rehydration.py
- tests/test_grok_agent.py
- tests/conftest.py

## License
MIT License (LICENSE at repo root; pyproject `license = { file = "LICENSE" }`)

## Dependency list
- Runtime: none (zero runtime dependencies; pure Python stdlib)
- requires-python: >=3.10
- Optional extras: anthropic>=0.40 (claude), openai>=1.66 (grok), mcp>=1.0 (mcp)
- Dev: pytest>=8

## Compatibility assessment
- Platform: Windows native supported (pure Python, no compiled extensions)
- Language: Python 3.10+. Fits Python runtime requirement.
- Runtime: in-process, no network required for core harness (provider adapters optional). Offline/credential-free operation supported when using MockAgent/no provider.
- Clean-room / external-capability-first: athena-loops/agentloop is independently maintained (luckeyfaraday), not kaldrax.git. Interface is orchestrator-worker-reviewer harness, not copied from kaldrax. MIT license permits reuse.
- Four roles: orchestrator coordinates decomposer/criteria/reviewer (planner/builder/reviewer/evaluator equivalent). Role separation is a Kaldrax-layer enforcement (agentloop does not hard-enforce "evaluator cannot be builder").
- Budget: `Budget` caps iterations, wall-clock, agent calls — termination guards present.
- Cycle/execute_cycle: `Orchestrator` runs iterations with `max_iterations` cap; `LoopResult`/`LoopState` track status.
- Durable persistence: `Checkpoint` hook for persisting progress; plan/state persistence to persistent-memory is Kaldrax-layer.
- Independent evaluator: `roles.py` provides `review_prompt`/`reviewer_system`/`build_feedback`; final verdict is Kaldrax-layer enforcement.

Gap: agentloop is an orchestration harness (goal → worker → reviewer loop), not a full four-role plan/assign/execute_cycle/enforce_budget system with persistent plan state. Kaldrax `coordination.*` interface (create_plan, assign_role, execute_cycle, get_status, enforce_budget) must be implemented as Kaldrax adapters around agentloop's Orchestrator/Budget/roles.

## Interface description (exposed APIs)
- `Orchestrator(agent, budget, success_criteria, ...)` — constructor
- `orchestrator.run(goal, ...) -> LoopResult` — run the orchestration loop
- `Budget(max_iterations, max_agent_calls, max_total_cost)` — budget limits
- `roles.decompose_prompt(goal)`, `roles.review_prompt(...)`, `roles.criteria_prompt(...)`, `roles.build_feedback(...)` — role prompt builders
- `roles.aggregate(results)` — aggregate worker outputs
- `scheduler.execute(...)` — iteration execution
- `verifier.CommandVerifier(...)` — command verification
- `worktree.Worktree(...)` — isolated worktree
- CLI: `agentloop` (orchestrator CLI), `agentloop-mcp` (MCP server)

Mapping to Kaldrax `coordination.*`: create_plan → Orchestrator run initialization; assign_role → role assignment via roles module (Kaldrax-enforced separation); execute_cycle → Orchestrator iteration; get_status/enforce_budget → Budget/LoopState inspection (Kaldrax adapter).

## Test evidence (existing tests in candidate)
- tests/test_orchestrator.py — orchestrator behavior tests
- tests/test_runs.py — run lifecycle tests
- tests/test_cli.py / test_cli_agent.py / test_cli_resolve.py — CLI tests
- tests/test_interaction.py — interaction tests
- tests/test_mcp_server.py — MCP server tests
- tests/test_worktree.py — worktree isolation tests
- tests/test_rehydration.py — rehydration/persistence tests
- pytest suite; pythonpath=["."], testpaths=["tests"] per pyproject
- No build executed during discovery.

No acceptance-level tests for the Kaldrax `coordination.*` interface exist in agentloop (expected: that interface is Kaldrax-authored glue).

## Selection rationale
- Requirement: planner/builder/reviewer/independent evaluator roles, cycle limits, budget limits, role separation, plan status, blocker recording.
- agentloop/agentloop implements the orchestrator→worker→reviewer pattern as a deterministic harness with `Budget` termination guards, `Orchestrator` loop, role-specific prompt systems (decomposer/criteria/reviewer), and checkpoint hooks.
- Zero runtime dependencies, MIT license, Python 3.10+, Windows-compatible.
- Provides the coordination loop primitive; four-role mapping, persistence, and role-separation enforcement added by Kaldrax adapters.

## Compliance with clean-room / external-capability-first constraints
- Independent upstream: yes (luckeyfaraday), not kaldrax.git.
- No source copied from kaldrax.git: confirmed.
- Interface not copied from kaldrax: agentloop exposes orchestrator/roles/scheduler; Kaldrax `coordination.*` interface is Kaldrax-authored.
- License recorded: MIT.
- No build scripts executed: confirmed.
- Builds in isolated/network-disabled runner: pure Python, no build step required.

## Verdict: SUITABLE (with Kaldrax adapter/role-separation/persistence layer)
