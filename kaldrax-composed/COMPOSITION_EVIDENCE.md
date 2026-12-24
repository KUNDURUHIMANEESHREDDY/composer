# Kaldrax Composition Evidence — wave 7, task t8

plan_id: kaldrax-composed-build
task_id: t8
wave: 7
artifact_dir: kaldrax-composed
depends_on: [t7] (satisfied — all 7 adapters created with contract tests)

## Summary

| Question | Answer |
|---|---|
| Composition manifest created? | yes — `kaldrax-composed/composition-manifest.yaml` |
| All 7 capabilities bound? | yes |
| Cross-component communication wired? | yes |
| Graph constraints weakened? | no |
| Placeholder modules found? | no |

## Capabilities bound (all 7, traced to acquired upstream code + Composer glue)

| # | capability-id | upstream | commit_sha | adapter_module | adapter_class | role |
|---|---|---|---|---|---|---|
| 1 | persistent-memory | rusqlite | 4bb1677a... | adapters.persistent_memory_adapter | PersistentMemoryAdapter | memory |
| 2 | bounded-execution | tenacity | 72a0d432... | adapters.bounded_execution_adapter | BoundedExecutionAdapter | execution-engine-retry |
| 3 | agent-coordination | agentloop | 1a32fb16... | adapters.agent_coordination_adapter | AgentCoordinationAdapter | agent-coordination-plane (3 roles) |
| 4 | repository-intelligence | tree-sitter | dd909459... | adapters.repository_intelligence_adapter | RepositoryIntelligenceAdapter | repository-intelligence |
| 5 | provider-adapters | litellm | 92e8285a... | adapters.provider_adapters_adapter | ProviderAdaptersAdapter | builder |
| 6 | local-cli | typer | 22c3b597... | adapters.local_cli_adapter | LocalCLIAdapter | execution-engine-cli |
| 7 | isolated-workspace | docker-py | 5eb575b0... | adapters.isolated_workspace_adapter | IsolatedWorkspaceAdapter | execution-engine-container |

Each adapter maps its real upstream interface (read from the acquired source at the pinned, SHA-256-verified commit) onto the Kaldrax shared contracts in `adapters/shared_contracts.py`, translates upstream errors via `adapters/error_propagation.py`, and manages per-capability state via `adapters/state_management.py`. Upstream handles are dependency-injected; none are constructed by the adapter. `kaldrax-composed/composition.py` is the Composer glue that assembles them through the DI `Container` — no placeholder modules.

## Cross-component communication wired

Chain (the example chain from the directive), each link a `KaldraxResult` passed through the DI container:

1. task-planner → agent-coordinator : `run_goal` → `run_goal` (agent-goal/agent-result)
2. agent-coordinator → repository-intelligence : `run_goal` → `parse` (agent-result/parse-source)
3. repository-intelligence → builder : `parse` → `complete` (parse-result/completion-request)
4. builder → execution-engine : `complete` → `run` (completion-response/retry-policy)
5. execution-engine → independent-evaluator : `run` → `run_goal` (execution-result/agent-goal)
6. independent-evaluator → memory : `run_goal` → `execute_sql` (agent-result/execute-sql)

Communication channels declared in the manifest (`cross_component_communication_channels`):
goal-decomposition-channel, parse-request-channel, build-request-channel,
execution-request-channel, evaluation-request-channel, persistence-channel.
Each names source, target, protocol (synchronous KaldraxResult via DI container).

Contract validations performed (`validate_links` in `composition.py`): every link is
checked that the source adapter exposes the declared output method and the target
adapter exposes the declared input method, and both declare non-empty
input/output schemas. All 6 links validate. Validation is against the actual
adapter interfaces (wave 6), not assumed surfaces.

## Event / execution coordination

- Bounded execution loops respecting retry/resource limits: `bounded-execution`
  adapter wraps `tenacity.Retrying` with `RetryPolicy` (max_attempts, wait_fixed_seconds,
  retry_on, reraise). Attempts/slept/completed recorded in `ExecutionResult`; upstream
  failures translate to `KaldraxError`, never swallowed.
- Agent assignment + shared context: `agent-coordination` agent-coordinator role
  runs goals through the injected orchestrator with shared context, state recorded
  per run under its own namespace.
- Independent evaluation separate from builder: `agent-coordination`
  independent-evaluator role is a distinct adapter instance with its own
  namespace/correlation id; builder is `provider-adapters` (litellm). The evaluator
  reviews builder output independently; `independent_evaluator_separate_from_builder: true`.

Event sinks declared: iteration_started, decomposed, aggregated, verification,
review, iteration_finished, phase_changed.

## Shared state management binding

- Adapter: `adapters.persistent_memory_adapter.PersistentMemoryAdapter` (rusqlite).
- `StateStore` is thread-safe and namespace-isolated; each capability works under its
  own namespace so cross-capability state leakage is impossible by construction.
- `CapabilityState` scopes reads/writes to namespace + correlation_id so two runs of
  the same capability never collide and two capabilities never see each other's state.
- Memory preserves approved information respecting project and agent boundaries
  (`namespace_isolation: true`, `respects_project_and_agent_boundaries: true`).
- Error propagation via `error_propagation.translate` / `propagate`: upstream errors
  chained as `__cause__`, never swallowed.

## Graph constraint status

`constraints_weakened: false`.

Reason: agent-coordination serves 3 roles (task-planner, agent-coordinator,
independent-evaluator), each requiring an isolated StateStore namespace and
correlation id so project and agent boundaries are respected. A single flat graph
node for agent-coordination would share state across these roles and weaken the
boundary constraint. The composition therefore decomposes into 4 verified
subgraphs integrated through explicit inter-capability contracts:

- `subgraphs/agent-coordination-plane.yaml` (agent-coordination × 3 roles)
- `subgraphs/repository-intelligence.yaml`
- `subgraphs/build-execution-plane.yaml` (provider-adapters, bounded-execution, local-cli, isolated-workspace)
- `subgraphs/persistent-memory.yaml`

No constraint is weakened. `subgraph_decomposition_used: true`,
`verified_subgraphs_integrated_via_explicit_contracts: true`,
`all_7_capabilities_bound: true`, `placeholder_modules_found: false`.

## No placeholder modules

Every capability maps to a real adapter module/class and a pinned upstream source
(commit_sha + sha256 recorded). `composition.py` contains no `placeholder`/`TODO`/
`FIXME` behavior. All behavior traces to acquired/adapted upstream code (the 7
adapters) plus Composer glue (`composition.py`). No upstream build scripts executed;
no host packages installed.

## Tests

- `kaldrax-composed/tests/test_composition_manifest.py` — manifest structure, all 7
  capabilities, inter-capability contracts with input/output schemas, chain links,
  communication channels, coordination wiring, shared-state binding, graph constraints
  not weakened, subgraph decomposition, no placeholders.
- `kaldrax-composed/tests/test_composition_wiring.py` — DI container binds all 7,
  adapters dependency-injected (not constructed), chain order, link validation against
  actual adapter interfaces, bounded-execution retry/resource limits, isolated
  agent-coordination namespaces, independent evaluator separate from builder,
  persistent-memory namespace isolation, no placeholders.

Run from `kaldrax-composed/adapters/` (manifest tests need `kaldrax-composed` on
`sys.path` for `yaml` and `composition`):
    pytest ../tests/test_composition_manifest.py ../tests/test_composition_wiring.py
