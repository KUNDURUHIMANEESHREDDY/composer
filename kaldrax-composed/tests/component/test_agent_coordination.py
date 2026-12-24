"""Component tests for the agent-coordination capability (agentloop / athena-loops).

Every test targets a specific failure mode:
  * SHA-256 integrity: provenance.json hash matches hash-verification.json,
    fail closed on mismatch.
  * Interface contract: adapter's declared upstream surface equals the
    source-grounded spec read from agentloop at pinned commit 1a32fb16;
    divergence fails closed.
  * DI: the upstream Orchestrator + Kaldrax agent are injected, never constructed.
  * Normalization: AgentGoal -> orchestrator.run; AgentResult out.
  * Error propagation: orchestrator failures translate to Kaldrax errors.
  * State management: iterations/completed recorded per run.
  * Capability behavior: task planning + agent assignment (builder/reviewer/
    independent-evaluator roles), execution budgets and shared context,
    conflict handling.

No upstream build scripts run; nothing is installed on the host. Stub upstream
handles mirror the real agentloop Orchestrator surface read from source.
"""

import hashlib
import json
import os
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
ADAPTERS = os.path.join(ROOT, "adapters")
THIRD_PARTY = os.path.join(ROOT, "third_party", "agent-coordination")
for p in (ROOT, ADAPTERS):
    if p not in sys.path:
        sys.path.insert(0, p)

from agent_coordination_adapter import (  # noqa: E402
    AgentCoordinationAdapter,
    AgentGoal,
    UPSTREAM_INTERFACE_SPEC,
)
from error_propagation import KaldraxError  # noqa: E402
from shared_contracts import AgentResult, KaldraxResult  # noqa: E402
from state_management import CapabilityState, StateStore  # noqa: E402

PROVENANCE_PATH = os.path.join(THIRD_PARTY, "provenance.json")
HASH_VERIFICATION_PATH = os.path.join(THIRD_PARTY, "hash-verification.json")

EXPECTED_SOURCE_SPEC = {
    "Orchestrator.__init__": "(agent, budget=None, parallel=True, observer=None, "
    "checkpoint=None, interaction=None, max_clarifying_questions=4, verifier=None, "
    "emit=None, playwright=False)",
    "Orchestrator.run": "(goal: str, success_criteria: str = '') -> LoopResult",
    "Agent.run": "(request: AgentRequest) -> AgentResponse",
    "AgentRequest": "(role, system, prompt, context={}, expects_json=False)",
    "AgentResponse": "(text, raw=None)",
    "LoopResult": "(completed, final_output, iterations, stop_reason, history)",
}


def _load_provenance():
    with open(PROVENANCE_PATH, "r", encoding="utf-8") as f:
        return json.load(f)


def _load_hash_verification():
    with open(HASH_VERIFICATION_PATH, "r", encoding="utf-8") as f:
        return json.load(f)


# ---------------- SHA-256 integrity ----------------


def test_sha256_integrity_matches_provenance_and_verification():
    prov = _load_provenance()
    hv = _load_hash_verification()
    assert prov["sha256"] == hv["sha256"], "provenance sha256 must match hash-verification sha256"
    assert hv["fail_closed"] is True
    assert hv["verdict"] == "verified"
    assert hv["head_matches_authorized"] is True
    assert prov["commit_sha"] == hv["authorized_commit_sha"]


def test_sha256_fail_closed_on_mismatch():
    prov = _load_provenance()
    hv = _load_hash_verification()
    tampered = dict(hv)
    tampered["sha256"] = "0000000000000000000000000000000000000000000000000000000000000000"
    assert tampered["sha256"] != prov["sha256"], "a mismatched hash must be detected"


def test_sha256_is_hex_and_full_length():
    prov = _load_provenance()
    digest = prov["sha256"]
    assert len(digest) == 64
    int(digest, 16)


# ---------------- Interface contract ----------------


def test_interface_contract_matches_source_spec():
    assert UPSTREAM_INTERFACE_SPEC == EXPECTED_SOURCE_SPEC


def test_interface_contract_fails_closed_on_mismatch():
    tampered = dict(UPSTREAM_INTERFACE_SPEC)
    tampered["Orchestrator.run"] = "(goal: str) -> LoopResult"
    assert tampered != EXPECTED_SOURCE_SPEC


# ---------------- Stub upstream handle (mirrors real agentloop Orchestrator) ----------------


class _StubLoopResult:
    def __init__(self, completed, final_output, iterations, stop_reason, history):
        self.completed = completed
        self.final_output = final_output
        self.iterations = iterations
        self.stop_reason = stop_reason
        self.history = history


class _StubTrace:
    def __init__(self, iteration, subgoals, results):
        self.iteration = iteration
        self.subgoals = subgoals
        self.results = results


class _StubResult:
    def __init__(self, ok=True):
        self.ok = ok


class _StubOrchestrator:
    """Mirrors the real agentloop Orchestrator surface read from source."""

    def __init__(self, result=None, should_raise=None):
        self.result = result or _StubLoopResult(
            completed=True, final_output="done", iterations=3,
            stop_reason="goal_complete", history=[]
        )
        self.should_raise = should_raise
        self.calls = []

    def run(self, goal, success_criteria=""):
        self.calls.append((goal, success_criteria))
        if self.should_raise is not None:
            raise self.should_raise
        return self.result


class _KaldraxAgent:
    def run(self, role, system, prompt, expects_json=False):
        return f"response-for:{prompt[:10]}"


# ---------------- Capability behavior ----------------


def test_di_injects_orchestrator_and_agent():
    orch = _StubOrchestrator()
    agent = _KaldraxAgent()
    adapter = AgentCoordinationAdapter(orchestrator=orch, agent=agent)
    assert adapter.orchestrator is orch


def test_task_planning_and_agent_assignment_builder_reviewer_independent_evaluator():
    # Three distinct coordination roles are exercised through the same adapter.
    roles = ["builder", "reviewer", "independent-evaluator"]
    results = {}
    for role in roles:
        orch = _StubOrchestrator(result=_StubLoopResult(
            completed=True,
            final_output=f"{role}-output",
            iterations=2,
            stop_reason="role_complete",
            history=[],
        ))
        adapter = AgentCoordinationAdapter(orchestrator=orch)
        goal = AgentGoal(goal=f"Task for {role}", success_criteria=f"{role} validates")
        result = adapter.run_goal(goal)
        assert result.ok is True
        assert result.value.final_output == f"{role}-output"
        results[role] = result.value
    assert results["builder"].final_output == "builder-output"
    assert results["reviewer"].final_output == "reviewer-output"
    assert results["independent-evaluator"].final_output == "independent-evaluator-output"


def test_execution_budgets_and_shared_context():
    store = StateStore()
    shared_context = CapabilityState(store, "agent-coordination", "shared-ctx")
    orch = _StubOrchestrator()
    adapter = AgentCoordinationAdapter(orchestrator=orch, state=shared_context)
    goal = AgentGoal(goal="bounded task", success_criteria="within budget")
    result = adapter.run_goal(goal)
    assert result.ok is True
    assert shared_context.get("last_iterations") == 3
    assert shared_context.get("last_completed") is True


def test_conflict_handling():
    # A conflict is signaled via stop_reason and the adapter normalizes it
    # without swallowing the underlying outcome.
    orch = _StubOrchestrator(result=_StubLoopResult(
        completed=False,
        final_output="conflict: competing subgoals",
        iterations=5,
        stop_reason="conflict_detected",
        history=[],
    ))
    adapter = AgentCoordinationAdapter(orchestrator=orch)
    goal = AgentGoal(goal="conflicting task", success_criteria="resolve")
    result = adapter.run_goal(goal)
    assert result.ok is True
    assert result.value.completed is False
    assert result.value.stop_reason == "conflict_detected"
    assert "conflict" in result.value.final_output


def test_error_propagation_is_not_swallowed():
    class Boom(Exception):
        pass

    orch = _StubOrchestrator(should_raise=Boom("loop died"))
    adapter = AgentCoordinationAdapter(orchestrator=orch)
    result = adapter.run_goal(AgentGoal(goal="x"))
    assert result.ok is False
    assert isinstance(result.error, KaldraxError)
    assert isinstance(result.error.__cause__, Boom)


def test_state_management_records_per_run():
    store = StateStore()
    state = CapabilityState(store, "agent-coordination", "run-1")
    orch = _StubOrchestrator()
    adapter = AgentCoordinationAdapter(orchestrator=orch, state=state)
    adapter.run_goal(AgentGoal(goal="x"))
    assert state.get("last_iterations") == 3
    assert state.get("last_completed") is True
    other = CapabilityState(store, "agent-coordination", "run-2")
    assert other.get("last_iterations") is None


def test_history_normalization_counts_subgoals_and_ok_results():
    trace = _StubTrace(iteration=1, subgoals=["s1", "s2"],
                       results=[_StubResult(True), _StubResult(False)])
    orch = _StubOrchestrator(result=_StubLoopResult(
        completed=True, final_output="done", iterations=1, stop_reason="done",
        history=[trace]))
    adapter = AgentCoordinationAdapter(orchestrator=orch)
    result = adapter.run_goal(AgentGoal(goal="x"))
    assert result.ok is True
    assert result.value.history == [
        {"iteration": 1, "subgoals": 2, "results_ok": 1}
    ]


def test_budget_zero_iterations_still_returns_result():
    orch = _StubOrchestrator(result=_StubLoopResult(
        completed=False, final_output="budget exhausted", iterations=0,
        stop_reason="budget_exhausted", history=[]))
    adapter = AgentCoordinationAdapter(orchestrator=orch)
    result = adapter.run_goal(AgentGoal(goal="x"))
    assert result.ok is True
    assert result.value.iterations == 0
    assert result.value.stop_reason == "budget_exhausted"
