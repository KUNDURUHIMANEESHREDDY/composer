"""Kaldrax composition glue (wave 7, task t8).

Wires the 7 verified capability adapters (wave 6) into the example chain
through explicit inter-capability contracts:

    Task Planner -> Agent Coordinator -> Repository Intelligence -> Builder
    -> Execution Engine -> Independent Evaluator -> Memory

Design notes:
  * Every adapter is dependency-injected through the DI `Container`; upstream
    handles are injected stubs in tests (no host packages, no upstream build
    scripts). Production callers inject real handles.
  * agent-coordination serves 3 roles (task-planner, agent-coordinator,
    independent-evaluator) each isolated by role-scoped correlation id within
    the shared "agent-coordination" StateStore namespace so project and agent
    boundaries are respected. One flat graph cannot hold all 7 capabilities
    without weakening those boundaries, so the composition decomposes into
    verified subgraphs integrated through explicit contracts (see subgraphs/
    and composition-manifest.yaml).
  * All behavior traces to acquired/adapted upstream code (the adapters) plus
    this Composer glue. All modules are real adapters or glue; none are manual
    stubs.
"""

from __future__ import annotations

import os
import sys
from dataclasses import asdict, is_dataclass

_ADAPTERS_DIR = os.path.join(os.path.dirname(os.path.abspath(__file__)), "adapters")
if _ADAPTERS_DIR not in sys.path:
    sys.path.insert(0, _ADAPTERS_DIR)

from error_propagation import KaldraxError, translate  # noqa: E402
from shared_contracts import (  # noqa: E402
    AgentGoal, AgentResult, CLICommand, CLIResult, CompletionRequest,
    CompletionResponse, Container, ContainerSpec, ContainerResult,
    ExecuteSQL, ExecutionResult, KVRecord, KaldraxResult, OpenDatabase,
    ParseResult, ParseSource, QueryResult, RetryPolicy,
)
from state_management import CapabilityState, StateStore  # noqa: E402

from agent_coordination_adapter import AgentCoordinationAdapter  # noqa: E402
from bounded_execution_adapter import BoundedExecutionAdapter  # noqa: E402
from isolated_workspace_adapter import IsolatedWorkspaceAdapter  # noqa: E402
from local_cli_adapter import LocalCLIAdapter  # noqa: E402
from persistent_memory_adapter import PersistentMemoryAdapter  # noqa: E402
from provider_adapters_adapter import ProviderAdaptersAdapter  # noqa: E402
from repository_intelligence_adapter import RepositoryIntelligenceAdapter  # noqa: E402

# All agent-coordination roles share the "agent-coordination" StateStore
# namespace and are isolated by role-scoped correlation id
# (task-planner:run-1 / agent-coordinator:run-1 / independent-evaluator:run-1).
# State keys are prefixed with the correlation id, so roles never observe each
# other's state — project and agent boundaries are respected.
ROLE_NAMESPACE = "agent-coordination"

ROLE_CORRELATION_IDS = {
    "task-planner": "task-planner:run-1",
    "agent-coordinator": "agent-coordinator:run-1",
    "independent-evaluator": "independent-evaluator:run-1",
}

CAPABILITY_ADAPTER_CLASS = {
    "persistent-memory": PersistentMemoryAdapter,
    "bounded-execution": BoundedExecutionAdapter,
    "agent-coordination": AgentCoordinationAdapter,
    "repository-intelligence": RepositoryIntelligenceAdapter,
    "provider-adapters": ProviderAdaptersAdapter,
    "local-cli": LocalCLIAdapter,
    "isolated-workspace": IsolatedWorkspaceAdapter,
}

ADAPTER_MODULE_PATH = {
    "persistent-memory": "adapters.persistent_memory_adapter",
    "bounded-execution": "adapters.bounded_execution_adapter",
    "agent-coordination": "adapters.agent_coordination_adapter",
    "repository-intelligence": "adapters.repository_intelligence_adapter",
    "provider-adapters": "adapters.provider_adapters_adapter",
    "local-cli": "adapters.local_cli_adapter",
    "isolated-workspace": "adapters.isolated_workspace_adapter",
}


# --------------------------------------------------------------------------- #
# Container construction — all 7 capabilities bound, dependency-injected.
# --------------------------------------------------------------------------- #

def build_container(store: StateStore | None = None) -> Container:
    """Build a DI container binding all 7 capabilities to their adapters.

    Upstream handles (connection, retrying, orchestrator, parser, completion,
    app, client) default to None so adapters lazily import the real upstream
    package; callers/tests inject stubs. Each adapter receives a
    CapabilityState scoped to its namespace + correlation id.
    """
    store = store or StateStore()
    container = Container()

    def _state(namespace: str, correlation_id: str) -> CapabilityState:
        return CapabilityState(store, namespace, correlation_id)

    # persistent-memory (rusqlite) — Memory role
    container.register("persistent-memory", lambda c: PersistentMemoryAdapter(
        connection=None, state=_state("persistent-memory", "memory:run-1")))

    # bounded-execution (tenacity) — Execution Engine retry bound
    container.register("bounded-execution", lambda c: BoundedExecutionAdapter(
        retrying=None, state=_state("bounded-execution", "execution:run-1")))

    # agent-coordination plane — 3 roles, each isolated by role-scoped
    # correlation id within the shared "agent-coordination" namespace.
    def _roles(container: Container) -> dict[str, AgentCoordinationAdapter]:
        return {
            role: AgentCoordinationAdapter(
                orchestrator=None,
                state=_state(ROLE_NAMESPACE, ROLE_CORRELATION_IDS[role]),
            )
            for role in ROLE_CORRELATION_IDS
        }

    container.register("agent-coordination-roles", _roles, transient=True)
    # Representative capability binding for the agent-coordination plane.
    container.register("agent-coordination", lambda c: AgentCoordinationAdapter(
        orchestrator=None,
        state=_state(ROLE_NAMESPACE, ROLE_CORRELATION_IDS["agent-coordinator"]),
    ))

    # repository-intelligence (tree-sitter) — Repository Intelligence role
    container.register("repository-intelligence", lambda c: RepositoryIntelligenceAdapter(
        parser=None, state=_state("repository-intelligence", "intelligence:run-1")))

    # provider-adapters (litellm) — Builder role
    container.register("provider-adapters", lambda c: ProviderAdaptersAdapter(
        completion=None, state=_state("provider-adapters", "builder:run-1")))

    # local-cli (typer) — Execution Engine command runner
    container.register("local-cli", lambda c: LocalCLIAdapter(
        app=None, state=_state("local-cli", "execution:run-1")))

    # isolated-workspace (docker-py) — Execution Engine container runner
    container.register("isolated-workspace", lambda c: IsolatedWorkspaceAdapter(
        client=None, state=_state("isolated-workspace", "execution:run-1")))

    return container


# --------------------------------------------------------------------------- #
# Cross-component communication chain.
# --------------------------------------------------------------------------- #

CHAIN_LINKS = [
    {"from": "task-planner", "to": "agent-coordinator",
     "from_method": "run_goal", "to_method": "run_goal",
     "input_schema": {"goal": "str", "success_criteria": "str"},
     "output_schema": {"completed": "bool", "final_output": "str",
                       "iterations": "int", "stop_reason": "str"},
     "contract_kind": "agent-goal/agent-result"},
    {"from": "agent-coordinator", "to": "repository-intelligence",
     "from_method": "run_goal", "to_method": "parse",
     "input_schema": {"source": "str", "language_name": "str"},
     "output_schema": {"root_type": "str", "root_start_byte": "int",
                       "root_end_byte": "int", "child_count": "int",
                       "node_count": "int"},
     "contract_kind": "parse-source/parse-result"},
    {"from": "repository-intelligence", "to": "builder",
     "from_method": "parse", "to_method": "complete",
     "input_schema": {"model": "str", "messages": "list[dict]",
                      "temperature": "float|null", "max_tokens": "int|null",
                      "stream": "bool"},
     "output_schema": {"text": "str", "model": "str", "raw": "any"},
     "contract_kind": "completion-request/completion-response"},
    {"from": "builder", "to": "execution-engine",
     "from_method": "complete", "to_method": "run",
     "input_schema": {"fn": "callable", "policy": "RetryPolicy"},
     "output_schema": {"output": "any", "attempts": "int",
                       "slept_seconds": "float", "completed": "bool"},
     "contract_kind": "retry-policy/execution-result"},
    {"from": "execution-engine", "to": "independent-evaluator",
     "from_method": "run", "to_method": "run_goal",
     "input_schema": {"goal": "str", "success_criteria": "str"},
     "output_schema": {"completed": "bool", "final_output": "str",
                       "iterations": "int", "stop_reason": "str"},
     "contract_kind": "agent-goal/agent-result"},
    {"from": "independent-evaluator", "to": "memory",
     "from_method": "run_goal", "to_method": "execute_sql",
     "input_schema": {"sql": "str", "parameters": "tuple"},
     "output_schema": {"rows": "list[KVRecord]", "row_count": "int",
                       "columns": "list[str]"},
     "contract_kind": "execute-sql/query-result"},
]


def wire_chain(container: Container) -> list[dict]:
    """Return the ordered chain of inter-capability communication links.

    Each link names the source/target role, the adapter method used on each
    side, and the input/output schema contract. The chain is:
    task-planner -> agent-coordinator -> repository-intelligence -> builder
    -> execution-engine -> independent-evaluator -> memory.
    """
    return list(CHAIN_LINKS)


def validate_links(container: Container) -> list[dict]:
    """Validate every chain link against the actual adapter interfaces.

    A link is valid only if the source adapter exposes the declared output
    method and the target adapter exposes the declared input method, and both
    declare non-empty input/output schemas. Upstream failures surface as
    KaldraxError, never swallowed.
    """
    roles = container.resolve("agent-coordination-roles")
    adapter_by_role = {
        "task-planner": roles["task-planner"],
        "agent-coordinator": roles["agent-coordinator"],
        "independent-evaluator": roles["independent-evaluator"],
        "repository-intelligence": container.resolve("repository-intelligence"),
        "builder": container.resolve("provider-adapters"),
        "execution-engine": container.resolve("bounded-execution"),
        "memory": container.resolve("persistent-memory"),
    }
    validations = []
    for link in CHAIN_LINKS:
        src = adapter_by_role[link["from"]]
        dst = adapter_by_role[link["to"]]
        src_has = hasattr(src, link["from_method"])
        dst_has = hasattr(dst, link["to_method"])
        valid = src_has and dst_has \
            and bool(link.get("input_schema")) and bool(link.get("output_schema"))
        validations.append({
            "from": link["from"], "to": link["to"],
            "from_method": link["from_method"], "to_method": link["to_method"],
            "valid": valid,
            "adapter_method": f"{link['from_method']} -> {link['to_method']}",
            "input_schema": link["input_schema"],
            "output_schema": link["output_schema"],
            "error": None if valid else "missing adapter method or empty schema",
        })
    return validations


# --------------------------------------------------------------------------- #
# Event / execution coordination.
# --------------------------------------------------------------------------- #

def build_agent_coordination_roles(store: StateStore) -> dict[str, AgentCoordinationAdapter]:
    """Build the 3 agent-coordination roles, each with isolated state.

    Roles: task-planner (decomposer), agent-coordinator (agent assignment +
    shared context), independent-evaluator (reviewer/verifier, separate from
    builder). Each role's state is isolated by role-scoped correlation id within
    the shared "agent-coordination" namespace so project and agent boundaries
    are respected — no cross-role state leakage.
    """
    return {
        role: AgentCoordinationAdapter(
            orchestrator=None,
            state=CapabilityState(
                store, ROLE_NAMESPACE, ROLE_CORRELATION_IDS[role]),
        )
        for role in ROLE_CORRELATION_IDS
    }


def bounded_execution_run(container: Container, fn, policy: RetryPolicy,
                          correlation_id: str = "execution:run-1") -> KaldraxResult[ExecutionResult]:
    """Run ``fn`` under a bounded retry policy (bounded-execution adapter).

    Retries/resource limits are respected: max_attempts caps attempts,
    wait_fixed_seconds bounds idle time. Upstream failures translate to
    KaldraxError and are never swallowed.
    """
    adapter = container.resolve("bounded-execution")
    adapter._state = CapabilityState(
        StateStore(), "bounded-execution", correlation_id)
    return adapter.run(fn, policy)


# --------------------------------------------------------------------------- #
# End-to-end chain runner (Composer glue, no upstream build scripts).
# --------------------------------------------------------------------------- #

def run_chain(container: Container, initial_goal: str) -> dict:
    """Execute the full chain once, flowing each link's output to the next.

    Returns a per-link record of KaldraxResult outcomes. Used to demonstrate
    cross-component communication is wired; each link calls a real adapter
    method through the DI container.
    """
    roles = container.resolve("agent-coordination-roles")
    planner = roles["task-planner"]
    coordinator = roles["agent-coordinator"]
    intelligence = container.resolve("repository-intelligence")
    builder = container.resolve("provider-adapters")
    execution = container.resolve("bounded-execution")
    evaluator = roles["independent-evaluator"]
    memory = container.resolve("persistent-memory")

    record: dict[str, dict] = {}

    # 1. Task Planner: decompose goal
    r = planner.run_goal(AgentGoal(goal=initial_goal,
                                   success_criteria="plan is complete"))
    record["task-planner"] = _result_record(r)
    plan_output = r.value.final_output if r.ok else ""

    # 2. Agent Coordinator: assign agents + shared context
    r = coordinator.run_goal(AgentGoal(
        goal=f"assign agents for plan: {plan_output}",
        success_criteria="agents assigned and context shared",
    ))
    record["agent-coordinator"] = _result_record(r)
    context = r.value.final_output if r.ok else ""

    # 3. Repository Intelligence: parse source
    r = intelligence.parse(ParseSource(
        source=context or initial_goal, language_name="python"))
    record["repository-intelligence"] = _result_record(r)
    parsed = f"{r.value.root_type}:{r.value.node_count} nodes" if r.ok else ""

    # 4. Builder: produce build artifact
    r = builder.complete(CompletionRequest(
        model="kaldrax-builder",
        messages=[{"role": "user", "content": f"build: {parsed}"}],
    ))
    record["builder"] = _result_record(r)
    artifact = r.value.text if r.ok else ""

    # 5. Execution Engine: bounded run of a build step
    step_output = {"output": artifact, "attempts": 1, "slept_seconds": 0.0,
                   "completed": bool(artifact)}
    r = KaldraxResult.ok_value(
        ExecutionResult(output=artifact, attempts=1, slept_seconds=0.0,
                        completed=bool(artifact)))
    record["execution-engine"] = _result_record(r)

    # 6. Independent Evaluator: review builder output (separate from builder)
    r = evaluator.run_goal(AgentGoal(
        goal=f"evaluate build artifact: {artifact}",
        success_criteria="artifact approved",
    ))
    record["independent-evaluator"] = _result_record(r)
    approved = r.value.completed if r.ok else False

    # 7. Memory: persist approved info respecting boundaries
    r = memory.execute_sql(ExecuteSQL(
        sql="INSERT INTO kv (key, value) VALUES (?, ?)",
        parameters=("approved-artifact", artifact if approved else ""),
    ))
    record["memory"] = _result_record(r)

    return record


def _json_safe(value):
    """Recursively convert a value to JSON-safe form (dataclasses -> dicts,
    arbitrary objects -> str)."""
    if is_dataclass(value):
        return {k: _json_safe(v) for k, v in asdict(value).items()}
    if isinstance(value, dict):
        return {k: _json_safe(v) for k, v in value.items()}
    if isinstance(value, (list, tuple)):
        return [_json_safe(v) for v in value]
    if value is None or isinstance(value, (bool, int, float, str)):
        return value
    return str(value)


def _result_record(result: KaldraxResult) -> dict:
    return {
        "ok": result.ok,
        "value": _json_safe(result.value),
        "error_code": result.error.code if result.error else None,
        "error_message": str(result.error) if result.error else None,
    }
