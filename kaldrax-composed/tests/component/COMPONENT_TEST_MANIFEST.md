# Kaldrax Component Test Manifest

Scope: one component test file per capability, authored for wave-8 task t13 (TDD, before t10 execution).
Location: `kaldrax-composed/tests/component/test_*.py`

Each test file independently:
1. Confirms SHA-256 integrity of the acquired source against `provenance.json` / `hash-verification.json` (fail closed on mismatch).
2. Validates the capability against the actual upstream interface (per-adapter `UPSTREAM_INTERFACE_SPEC` vs source-grounded `EXPECTED_SOURCE_SPEC`, fail closed on mismatch).
3. Exercises real capability behavior via DI-injected stub upstream handles (no simulated success, no host packages, no upstream build scripts).
4. Runs independently of other capabilities.

| # | Capability | Test file | Upstream | Pinned commit | SHA-256 | Interface contract validated | Simulated success |
|---|---|---|---|---|---|---|---|
| 1 | persistent-memory | `test_persistent_memory.py` | rusqlite | `4bb1677afb1cbce971dc95cf396ace6c04bfd3b2` | `6E9364...E0A7F` | yes (rusqlite Connection surface) | no |
| 2 | bounded-execution | `test_bounded_execution.py` | tenacity | `72a0d432ffbd14ef7f5d8d41798a3c296db53cfd` | `224F5C...7F88` | yes (tenacity Retrying surface) | no |
| 3 | agent-coordination | `test_agent_coordination.py` | agentloop | `1a32fb161c49607a9c6bbd2c5b67a25d08f5b4eb` | `450936...CB9F` | yes (Orchestrator/Agent surface) | no |
| 4 | repository-intelligence | `test_repository_intelligence.py` | tree-sitter | `dd909459af39a0dabdbbf3762626f5bbd10bd7bb` | `7C4C68...B2` | yes (tree-sitter C API surface) | no |
| 5 | provider-adapters | `test_provider_adapters.py` | litellm | `92e8285a7e92fdfb300419b406d6c397b00ceebd` | `C9385B...10E` | yes (litellm completion surface) | no |
| 6 | local-cli | `test_local_cli.py` | typer | `22c3b597b15ea3d154108adaff709ac3de299fcb` | `BAC33B...CA1` | yes (typer.Typer surface) | no |
| 7 | isolated-workspace | `test_isolated_workspace.py` | docker-py | `5eb575b01de0dee1e72294b4f70e02056eef331c` | `E70F22...691` | yes (docker-py DockerClient surface) | no |

## Per-capability test scope

### 1. persistent-memory (rusqlite)
- SHA-256 integrity vs `provenance.json`/`hash-verification.json` (fail closed).
- Interface contract: `UPSTREAM_INTERFACE_SPEC == EXPECTED_SOURCE_SPEC` (rusqlite `Connection.open`, `open_in_memory`, `execute`, `query_row`, `prepare`, `rusqlite::Error`).
- DI: upstream connection injected, never constructed.
- Open/close round trip.
- Read/write a project-scoped record, durable across restart simulation (new adapter over same handle).
- Agent-private vs shared memory boundaries (namespace isolation).
- Expiration and retrieval (missing key returns None).
- Error propagation not swallowed (`__cause__` chained).
- Per-run state management isolation.

### 2. bounded-execution (tenacity)
- SHA-256 integrity vs `provenance.json`/`hash-verification.json` (fail closed).
- Interface contract: `UPSTREAM_INTERFACE_SPEC == EXPECTED_SOURCE_SPEC` (tenacity `Retrying`, `stop_after_attempt`, `wait_fixed`, `retry_if_exception_type`, `RetryError`, `TryAgain`).
- DI: upstream `Retrying` injected, never constructed.
- Bounded retry loop with `stop_after_attempt` hard cap (attempts never exceed max).
- Feedback-driven correction: retry on failure, stop on success.
- Failure classification: transient vs permanent errors, durable run evidence even on failure.
- Per-run state management isolation.

### 3. agent-coordination (agentloop)
- SHA-256 integrity vs `provenance.json`/`hash-verification.json` (fail closed).
- Interface contract: `UPSTREAM_INTERFACE_SPEC == EXPECTED_SOURCE_SPEC` (Orchestrator `__init__`/`.run`, Agent `run`, `AgentRequest`/`AgentResponse`, `LoopResult`).
- DI: upstream Orchestrator + Kaldrax agent injected, never constructed.
- Task planning + agent assignment: builder, reviewer, independent-evaluator roles produce independent results.
- Execution budgets and shared context (iterations/completed durably recorded).
- Conflict handling: `stop_reason="conflict_detected"` normalized without swallowing outcome.
- Error propagation not swallowed.
- Per-run state management isolation.

### 4. repository-intelligence (tree-sitter)
- SHA-256 integrity vs `provenance.json`/`hash-verification.json` (fail closed).
- Interface contract: `UPSTREAM_INTERFACE_SPEC == EXPECTED_SOURCE_SPEC` (tree-sitter C API: `ts_parser_new`, `ts_parser_delete`, `ts_parser_set_language`, `ts_parser_parse_string`, `ts_tree_root_node`, `ts_node_type`, `ts_node_start_byte`, `ts_node_end_byte`, `ts_node_child_count`, `ts_node_child`, `TREE_SITTER_LANGUAGE_VERSION`).
- DI: upstream parser injected, never constructed.
- Multi-language parsing: rust, python, javascript sources (symbol indexing, dependency graph child traversal, import resolution from root node type/byte ranges).
- Change impact analysis (read-only inspection: source string unchanged after parse).
- Relevant test selection driven by node types in parsed tree.
- Error propagation not swallowed.
- Per-run state management isolation.

### 5. provider-adapters (litellm)
- SHA-256 integrity vs `provenance.json`/`hash-verification.json` (fail closed).
- Interface contract: `UPSTREAM_INTERFACE_SPEC == EXPECTED_SOURCE_SPEC` (litellm `completion`/`accompletion` surface).
- DI: upstream completion callable injected, never constructed.
- Common provider interface: `CompletionRequest` -> `litellm.completion` -> `CompletionResponse`.
- Timeout handling: timeout forwarded upstream.
- Error recovery: failures translated to `KaldraxError` with `__cause__` chained, never swallowed.
- Local model support: local model name passed through unchanged.
- Credential-free offline mode: no `api_key` required for local model invocation.
- Streaming response collected into text.
- Per-run state management isolation.

### 6. local-cli (typer)
- SHA-256 integrity vs `provenance.json`/`hash-verification.json` (fail closed).
- Interface contract: `UPSTREAM_INTERFACE_SPEC == EXPECTED_SOURCE_SPEC` (typer `Typer.__init__`, `.command`, `.callback`, `.add_typer`, `.__call__`, `get_command`).
- DI: upstream Typer app injected, never constructed.
- Task execution: `CLICommand` -> `app(*args)` -> `CLIResult` (exit_code/stdout/stderr).
- Project inspection command output captured.
- Memory search command output captured.
- Approval/review command captured with exit code.
- Run history/evidence retrieval captured.
- Non-zero exit code reported, not swallowed.
- Error propagation not swallowed.
- stdout/stderr captured separately.
- Per-run state management isolation.

### 7. isolated-workspace (docker-py)
- SHA-256 integrity vs `provenance.json`/`hash-verification.json` (fail closed).
- Interface contract: `UPSTREAM_INTERFACE_SPEC == EXPECTED_SOURCE_SPEC` (docker-py `DockerClient.__init__`, `from_env`, `from_context`, `client.api`, `client.containers`, `client.images`).
- DI: upstream DockerClient injected, never constructed.
- Separate candidate workspace creation: distinct `ContainerSpec` values produce isolated runs with distinct container ids.
- Safe file ops: file operations expressed as container commands, no host file access.
- Controlled subprocess execution + verification: container runs verification command, status/logs captured for rollback decisions (non-running status = tear down).
- Rollback: non-running container status signals workspace teardown.
- No unauthorized deployment: adapter only delegates to injected client, never initiates host deployment.
- Error propagation not swallowed.
- Per-run state management isolation.
- No host execution: adapter does not start processes itself.

## Integrity notes
- All SHA-256 digests are 64-character hex strings matching `provenance.json` and `hash-verification.json`.
- `hash-verification.json` records `fail_closed: true` and `verdict: "verified"` for every capability.
- `head_matches_authorized: true` for every capability (observed HEAD == authorized pinned commit).
- No upstream build scripts are executed; no packages are installed on the host; no containers run on the host.
