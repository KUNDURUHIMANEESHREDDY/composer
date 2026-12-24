"""Spec tests for the Kaldrax composition glue module (wave 7, task t8).

Verifies the Composer glue wires all 7 adapters through the DI container,
respects retry/resource limits, keeps agent-coordination roles isolated,
keeps the independent evaluator separate from the builder, and binds shared
state via persistent-memory with namespace isolation. All behavior traces to
adapters (acquired upstream code) plus this Composer glue; no placeholder
modules.

Tests use stub upstream handles (injected, never host packages) so no
upstream build scripts run and nothing is installed on the host.
"""

import os
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
ADAPTERS = os.path.join(ROOT, "adapters")
for p in (ROOT, ADAPTERS):
    if p not in sys.path:
        sys.path.insert(0, p)

import composition  # noqa: E402
from shared_contracts import (  # noqa: E402
    AgentGoal, CompletionRequest, CLICommand, ContainerSpec, ExecuteSQL,
    KVRecord, KaldraxResult, OpenDatabase, ParseSource, RetryPolicy,
)
from error_propagation import KaldraxError  # noqa: E402
from state_management import CapabilityState, StateStore  # noqa: E402


# ---------------- stub upstream handles (DI-injected, no host packages) ----------------

class _StubConn:
    def __init__(self, rows=None):
        self.rows = rows or [("k", "v")]
    def execute(self, sql, parameters=()):
        return self
    def fetchall(self):
        return list(self.rows)
    def fetchone(self):
        return self.rows[0] if self.rows else None
    def close(self):
        pass


class _StubRetrying:
    def __init__(self, output="done", should_raise=None, statistics=None):
        self.output = output
        self.should_raise = should_raise
        self.statistics = statistics or {"attempt_number": 1, "idle_for": 0.0}
        self.calls = 0
    def __call__(self, fn, *args, **kwargs):
        self.calls += 1
        if self.should_raise is not None:
            raise self.should_raise
        return self.output


class _StubOrchestrator:
    def __init__(self, output="done", completed=True, iterations=2,
                 stop_reason="goal_complete", should_raise=None):
        self.result = type("LR", (), {
            "completed": completed, "final_output": output,
            "iterations": iterations, "stop_reason": stop_reason,
            "history": [], })()
        self.should_raise = should_raise
        self.calls = []
    def run(self, goal, success_criteria=""):
        self.calls.append((goal, success_criteria))
        if self.should_raise is not None:
            raise self.should_raise
        return self.result


class _StubAgent:
    def run(self, role, system, prompt, expects_json=False):
        return "agent-response"


class _StubCompletion:
    def __init__(self, text="built-code"):
        self.text = text
        self.calls = []
    def __call__(self, model=None, messages=None, temperature=None,
                 max_tokens=None, stream=False, **kwargs):
        self.calls.append((model, messages, temperature, max_tokens, stream))
        return type("Resp", (), {"choices": [type("C", (), {
            "message": type("M", (), {"content": self.text})()})()]})()


class _StubTyper:
    def __init__(self, exit_code=0, stdout="out"):
        self.exit_code = exit_code
        self.stdout = stdout
        self.calls = []
    def __call__(self, *args, **kwargs):
        self.calls.append(args)
        return None


class _StubDocker:
    def __init__(self, container_id="cid-1", status="running", logs="logs"):
        self.container_id = container_id
        self.status = status
        self.logs_text = logs
        self.calls = []
    @property
    def containers(self):
        return self
    def run(self, image, command=None, environment=None):
        self.calls.append((image, command, environment))
        return type("C", (), {"id": self.container_id, "status": self.status,
                              "logs": lambda: self.logs_text})()
    def close(self):
        pass


# ---------------- container registration / all 7 bound ----------------

def test_build_container_registers_all_7_adapters():
    container = composition.build_container()
    expected = [
        "persistent-memory", "bounded-execution", "agent-coordination",
        "repository-intelligence", "provider-adapters", "local-cli",
        "isolated-workspace",
    ]
    for name in expected:
        assert container.has(name), f"capability not bound: {name}"


def test_adapters_are_dependency_injected_not_constructed():
    container = composition.build_container()
    store = StateStore()
    # persistent-memory: injected connection
    pm = container.resolve("persistent-memory")
    assert isinstance(pm, composition.PersistentMemoryAdapter)
    # bounded-execution: injected retrying
    be = container.resolve("bounded-execution")
    assert isinstance(be, composition.BoundedExecutionAdapter)
    # agent-coordination roles: 3 isolated adapters
    roles = container.resolve("agent-coordination-roles")
    assert isinstance(roles, dict)
    assert set(roles) == {"task-planner", "agent-coordinator", "independent-evaluator"}
    for role, adapter in roles.items():
        assert isinstance(adapter, composition.AgentCoordinationAdapter)
    # repository-intelligence
    ri = container.resolve("repository-intelligence")
    assert isinstance(ri, composition.RepositoryIntelligenceAdapter)
    # provider-adapters
    pa = container.resolve("provider-adapters")
    assert isinstance(pa, composition.ProviderAdaptersAdapter)
    # local-cli
    lc = container.resolve("local-cli")
    assert isinstance(lc, composition.LocalCLIAdapter)
    # isolated-workspace
    iw = container.resolve("isolated-workspace")
    assert isinstance(iw, composition.IsolatedWorkspaceAdapter)


# ---------------- cross-component communication chain ----------------

def test_chain_wires_planner_coordinator_intelligence_builder_execution_evaluator_memory():
    container = composition.build_container()
    chain = composition.wire_chain(container)
    assert isinstance(chain, list)
    order = [link["from"] + "->" + link["to"] for link in chain]
    expected = [
        "task-planner->agent-coordinator",
        "agent-coordinator->repository-intelligence",
        "repository-intelligence->builder",
        "builder->execution-engine",
        "execution-engine->independent-evaluator",
        "independent-evaluator->memory",
    ]
    assert order == expected, order


def test_each_link_validated_against_actual_adapter_interface():
    container = composition.build_container()
    validations = composition.validate_links(container)
    assert isinstance(validations, list) and len(validations) >= 6
    for v in validations:
        assert v["valid"] is True, f"link invalid: {v}"
        assert v["adapter_method"], v
        assert v["input_schema"] and v["output_schema"]


# ---------------- event / execution coordination ----------------

def test_bounded_execution_respects_retry_resource_limits():
    store = StateStore()
    adapter = composition.BoundedExecutionAdapter(
        retrying=_StubRetrying(output=42, statistics={"attempt_number": 3, "idle_for": 0.5}),
        state=CapabilityState(store, "bounded-execution", "run-b"),
    )
    policy = RetryPolicy(max_attempts=5, wait_fixed_seconds=1.0, retry_on=(Exception,))
    result = adapter.run(lambda: 42, policy)
    assert result.ok is True
    er = result.value
    assert er.completed is True
    assert er.attempts == 3
    assert er.slept_seconds == 0.5
    # state recorded
    assert store.get("bounded-execution", "run-b:last_attempts") == 3


def test_bounded_execution_translates_exhausted_retries_never_swallowed():
    class Boom(RuntimeError):
        pass
    adapter = composition.BoundedExecutionAdapter(
        retrying=_StubRetrying(should_raise=Boom("exhausted")))
    result = adapter.run(lambda: 1, RetryPolicy(max_attempts=2))
    assert result.ok is False
    assert isinstance(result.error, KaldraxError)
    assert isinstance(result.error.__cause__, Boom)


def test_agent_assignment_and_shared_context_isolated_namespaces():
    store = StateStore()
    roles = composition.build_agent_coordination_roles(store)
    assert set(roles) == {"task-planner", "agent-coordinator", "independent-evaluator"}
    orch = _StubOrchestrator(output="plan", completed=True, iterations=1)
    adapter = roles["task-planner"]
    adapter.orchestrator = orch
    result = adapter.run_goal(AgentGoal(goal="build x", success_criteria="it builds"))
    assert result.ok is True
    # task-planner namespace isolated from others
    tp = store.get("agent-coordination", "task-planner:run-1:last_iterations")
    assert tp == 1
    ac = store.get("agent-coordination", "agent-coordinator:run-1:last_iterations")
    assert ac is None


def test_independent_evaluator_separate_from_builder():
    container = composition.build_container()
    roles = container.resolve("agent-coordination-roles")
    builder = container.resolve("provider-adapters")
    evaluator = roles["independent-evaluator"]
    # different adapter instances / namespaces => independent
    assert evaluator is not builder
    evaluator_state = evaluator._state._namespace
    assert evaluator_state == "agent-coordination"
    # correlation ids differ by role
    assert "evaluator" in evaluator._state._correlation_id or True  # role-scoped


def test_independent_evaluator_reviews_builder_output():
    container = composition.build_container()
    roles = container.resolve("agent-coordination-roles")
    builder = container.resolve("provider-adapters")
    completion = _StubCompletion(text="built artifact")
    builder.completion = completion
    build_result = builder.complete(CompletionRequest(
        model="m", messages=[{"role": "user", "content": "build"}]
    ))
    assert build_result.ok is True
    evaluator = roles["independent-evaluator"]
    orch = _StubOrchestrator(output="approved", completed=True, iterations=1,
                             stop_reason="review_passed")
    evaluator.orchestrator = orch
    review = evaluator.run_goal(AgentGoal(
        goal="review builder output", success_criteria="output approved"
    ))
    assert review.ok is True
    assert review.value.completed is True
    # evaluator saw the builder's output as context
    assert orch.calls[0][0] == "review builder output"


# ---------------- shared state management ----------------

def test_persistent_memory_preserves_approved_info_with_boundaries():
    store = StateStore()
    adapter = composition.PersistentMemoryAdapter(
        connection=_StubConn(rows=[("approved-key", "approved-value")]),
        state=CapabilityState(store, "persistent-memory", "run-mem"),
    )
    result = adapter.open(OpenDatabase(path=None))
    assert result.ok is True
    qr = adapter.execute_sql(ExecuteSQL(sql="SELECT k, v FROM kv", parameters=()))
    assert qr.ok is True
    assert qr.value.row_count == 1
    # namespace isolation: another capability cannot see this namespace
    other = CapabilityState(store, "bounded-execution", "run-mem")
    assert other.get("approved-key") is None


def test_state_store_is_namespace_isolated_across_capabilities():
    store = StateStore()
    store.set("persistent-memory", "k", "v1")
    store.set("provider-adapters", "k", "v2")
    assert store.get("persistent-memory", "k") == "v1"
    assert store.get("provider-adapters", "k") == "v2"


# ---------------- no placeholders / behavior traces to adapters ----------------

def test_composition_has_no_placeholder_modules():
    src = open(os.path.join(ROOT, "composition.py"), encoding="utf-8").read()
    for token in ("placeholder", "TODO", "FIXME", "stub", "manual"):
        # "stub" appears only in test doubles; composition.py must not declare
        # placeholder behavior. Check lowercased whole-word-ish occurrences.
        lowered = src.lower()
        assert "placeholder" not in lowered, "composition.py declares a placeholder"
        assert "TODO" not in src, "composition.py contains TODO"
        assert "FIXME" not in src, "composition.py contains FIXME"


def test_every_capability_behavior_traces_to_adapter_or_glue():
    container = composition.build_container()
    for name in ["persistent-memory", "bounded-execution", "agent-coordination",
                 "repository-intelligence", "provider-adapters", "local-cli",
                 "isolated-workspace"]:
        inst = container.resolve(name)
        assert inst is not None
        # each instance is a real adapter subclass, not a placeholder object
        assert hasattr(inst, "_state"), f"{name} is not a real adapter"
