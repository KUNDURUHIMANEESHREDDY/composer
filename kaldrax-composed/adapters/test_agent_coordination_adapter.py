"""Contract tests for the agent-coordination (agentloop) adapter.

Failure modes covered:
  * DI: upstream Orchestrator + Kaldrax agent injected, never constructed.
  * Normalization: AgentGoal -> orchestrator.run; AgentResult out.
  * Error propagation: orchestrator failures translate to Kaldrax errors.
  * State management: iterations/completed recorded per run.
  * Interface contract: declared upstream surface == source-grounded spec
    (fail closed).
"""

from agent_coordination_adapter import (
    AgentCoordinationAdapter,
    AgentGoal,
    UPSTREAM_INTERFACE_SPEC,
)
from error_propagation import KaldraxError
from state_management import CapabilityState, StateStore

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


def test_di_injects_orchestrator_and_agent():
    orch = _StubOrchestrator()
    agent = _KaldraxAgent()
    adapter = AgentCoordinationAdapter(orchestrator=orch, agent=agent)
    assert adapter.orchestrator is orch


def test_normalizes_goal_to_agent_result():
    orch = _StubOrchestrator()
    adapter = AgentCoordinationAdapter(orchestrator=orch)
    goal = AgentGoal(goal="Build a thing", success_criteria="It builds")
    result = adapter.run_goal(goal)
    assert result.ok is True
    ar = result.value
    assert ar.completed is True
    assert ar.final_output == "done"
    assert ar.iterations == 3
    assert ar.stop_reason == "goal_complete"
    assert orch.calls == [("Build a thing", "It builds")]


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
    trace = _StubTrace(iteration=1, subgoals=["s1", "s2"], results=[_StubResult(True), _StubResult(False)])
    orch = _StubOrchestrator(result=_StubLoopResult(
        completed=True, final_output="done", iterations=1, stop_reason="done",
        history=[trace]))
    adapter = AgentCoordinationAdapter(orchestrator=orch)
    result = adapter.run_goal(AgentGoal(goal="x"))
    assert result.ok is True
    assert result.value.history == [
        {"iteration": 1, "subgoals": 2, "results_ok": 1}
    ]


def test_interface_contract_matches_source_spec():
    assert UPSTREAM_INTERFACE_SPEC == EXPECTED_SOURCE_SPEC
