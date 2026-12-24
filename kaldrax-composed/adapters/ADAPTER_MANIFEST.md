# Kaldrax Composed — Adapter Manifest

Generated for plan `kaldrax-composed-build`, wave 6, task t7. Each capability
acquired in wave 5 (t6, SHA-256 + provenance verified) has exactly one adapter
under `kaldrax-composed/adapters/`. Every adapter maps the **actual upstream
interface** (read from the acquired source, not assumed) onto the Kaldrax shared
data contracts in `shared_contracts.py`, is dependency-injected, translates
upstream errors via `error_propagation.py`, and manages per-capability state via
`state_management.py`. Each adapter has a per-adapter interface-contract test
that fails closed if the declared upstream surface diverges from the source.

## Upstream capability sources (pinned, SHA-256 verified)

| # | capability-id | upstream | commit | license |
|---|---|---|---|---|
| 1 | persistent-memory | rusqlite | 4bb1677afb1cbce971dc95cf396ace6c04bfd3b2 | MIT |
| 2 | bounded-execution | tenacity | 72a0d432ffbd14ef7f5d8d41798a3c296db53cfd | Apache-2.0 |
| 3 | agent-coordination | agentloop (athena-loops) | 1a32fb161c49607a9c6bbd2c5b67a25d08f5b4eb | MIT |
| 4 | repository-intelligence | tree-sitter | dd909459af39a0dabdbbf3762626f5bbd10bd7bb | MIT |
| 5 | provider-adapters | litellm | 92e8285a7e92fdfb300419b406d6c397b00ceebd | MIT |
| 6 | local-cli | typer | 22c3b597b15ea3d154108adaff709ac3de299fcb | MIT |
| 7 | isolated-workspace | docker-py | 5eb575b01de0dee1e72294b4f70e02056eef331c | Apache-2.0 |

## Adapter inventory

| capability-id | adapter file | upstream interface wrapped | contract test | status |
|---|---|---|---|---|
| persistent-memory | `persistent_memory_adapter.py` | `rusqlite.Connection` (`open`, `open_in_memory`, `execute`, `query_row`, `prepare`; error `rusqlite::Error`) | `test_persistent_memory_adapter.py` | implemented |
| bounded-execution | `bounded_execution_adapter.py` | `tenacity.Retrying` (`__init__`, `__call__`), `stop_after_attempt`, `wait_fixed`, `retry_if_exception_type`, `RetryError`, `TryAgain` | `test_bounded_execution_adapter.py` | implemented |
| agent-coordination | `agent_coordination_adapter.py` | `agentloop.Orchestrator` (`__init__`, `run`), `Agent.run(request) -> AgentResponse`, `AgentRequest`/`AgentResponse` | `test_agent_coordination_adapter.py` | implemented |
| repository-intelligence | `repository_intelligence_adapter.py` | tree-sitter C API (`ts_parser_new`, `ts_parser_delete`, `ts_parser_set_language`, `ts_parser_parse_string`, `ts_tree_root_node`, `ts_node_type/start_byte/end_byte/child_count/child`) | `test_repository_intelligence_adapter.py` | implemented |
| provider-adapters | `provider_adapters_adapter.py` | `litellm.completion(model, messages, ...) -> ModelResponse \| CustomStreamWrapper`, `accompletion` | `test_provider_adapters_adapter.py` | implemented |
| local-cli | `local_cli_adapter.py` | `typer.Typer` (`__init__`, `command`, `callback`, `add_typer`, `__call__`), `get_command` | `test_local_cli_adapter.py` | implemented |
| isolated-workspace | `isolated_workspace_adapter.py` | `docker.DockerClient` (`__init__`, `from_env`, `from_context`, `.api`, `.containers`, `.images`) | `test_isolated_workspace_adapter.py` | implemented |

## Shared modules

| file | purpose |
|---|---|
| `shared_contracts.py` | Kaldrax data contracts (`KVRecord`, `QueryResult`, `RetryPolicy`, `ExecutionResult`, `AgentGoal`, `AgentResult`, `ParseResult`, `CompletionRequest/Response`, `CLICommand/Result`, `ContainerSpec/Result`, `CapabilityRef`, `KaldraxResult`) + DI `Container` |
| `error_propagation.py` | `KaldraxError` hierarchy (`UpstreamError`, `AdapterError`, `ConfigError`, `NotFoundError`, `TimeoutError`, `ValidationError`) + `translate()` / `propagate()` |
| `state_management.py` | `StateStore` (thread-safe, namespace-isolated), `CapabilityState`, `RunContext` |

## ACQUISITION-to-adapter mapping

ACQUISITION (kaldrax-composed-build, the BIC/SWIFT routing identifier for this build wave) maps one-to-one to each capability-id above:

| ACQUISITION segment | capability-id | adapter |
|---|---|---|
| persistent-memory | persistent-memory | `persistent_memory_adapter.py` |
| bounded-execution | bounded-execution | `bounded_execution_adapter.py` |
| agent-coordination | agent-coordination | `agent_coordination_adapter.py` |
| repository-intelligence | repository-intelligence | `repository_intelligence_adapter.py` |
| provider-adapters | provider-adapters | `provider_adapters_adapter.py` |
| local-cli | local-cli | `local_cli_adapter.py` |
| isolated-workspace | isolated-workspace | `isolated_workspace_adapter.py` |

## Contract-test pass/fail status

Each test file asserts:
1. DI — upstream handle injected, never constructed by the adapter.
2. Normalization — Kaldrax contracts in/out map to upstream calls.
3. Error propagation — upstream failures surface as `KaldraxError` with the original cause chained (never swallowed).
4. State management — per-run state recorded and namespace-isolated.
5. Interface contract — `adapter.UPSTREAM_INTERFACE_SPEC` equals the source-grounded spec; any divergence fails closed and flags the capability.

Tests run with `pytest` from `kaldrax-composed/adapters/`. No upstream build scripts are executed and no host packages are imported at module import time (upstream packages are imported lazily inside methods; tests use stubs mirroring the real upstream surface read from source).
