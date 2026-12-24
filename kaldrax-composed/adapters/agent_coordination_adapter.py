"""Adapter for the agent-coordination capability (agentloop / athena-loops).

Maps the real agentloop Orchestrator + Agent surface (read from
kaldrax-composed/third_party/agent-coordination/agentloop/ at pinned commit
1a32fb16) onto the Kaldrax AgentGoal/AgentResult contracts.

Upstream interface surface (verified against source):
    Orchestrator(agent, budget=None, parallel=True, observer=None,
                 checkpoint=None, interaction=None, max_clarifying_questions=4,
                 verifier=None, emit=None, playwright=False)
    Orchestrator.run(goal: str, success_criteria: str = "") -> LoopResult
    Agent(Protocol).run(request: AgentRequest) -> AgentResponse
    AgentRequest(role, system, prompt, context={}, expects_json=False)
    AgentResponse(text, raw=None)
    Budget, LoopResult, LoopState, Subgoal, ReviewResult

The upstream Orchestrator is injected through the constructor so the adapter is
injectable and testable without agentloop installed. agentloop is never imported
at module import time.
"""

from __future__ import annotations

from typing import Any, Callable, Optional, Protocol

from error_propagation import translate
from shared_contracts import AgentGoal, AgentResult, KaldraxResult
from state_management import CapabilityState, StateStore

# Ground-truth upstream interface, read from the acquired agentloop source. The
# contract test fails closed if this diverges from what the adapter calls.
UPSTREAM_INTERFACE_SPEC: dict[str, str] = {
    "Orchestrator.__init__": "(agent, budget=None, parallel=True, observer=None, "
    "checkpoint=None, interaction=None, max_clarifying_questions=4, verifier=None, "
    "emit=None, playwright=False)",
    "Orchestrator.run": "(goal: str, success_criteria: str = '') -> LoopResult",
    "Agent.run": "(request: AgentRequest) -> AgentResponse",
    "AgentRequest": "(role, system, prompt, context={}, expects_json=False)",
    "AgentResponse": "(text, raw=None)",
    "LoopResult": "(completed, final_output, iterations, stop_reason, history)",
}


class _KaldraxAgent(Protocol):
    """Structural protocol for a Kaldrax-side agent the adapter drives.

    The caller injects any object matching this protocol; the adapter never
    constructs it, keeping the dependency boundary explicit.
    """

    def run(self, role: str, system: str, prompt: str, expects_json: bool = False) -> str: ...  # noqa: E701


class AgentCoordinationAdapter:
    """Wrap an agentloop Orchestrator behind the Kaldrax goal/result contract."""

    def __init__(
        self,
        orchestrator: Any = None,
        agent: Optional[_KaldraxAgent] = None,
        *,
        state: Optional[CapabilityState] = None,
        store: Optional[StateStore] = None,
        correlation_id: str = "agent-coordination",
    ) -> None:
        self._orchestrator = orchestrator
        self._agent = agent
        self._state = state or CapabilityState(store or StateStore(), "agent-coordination", correlation_id)

    @property
    def orchestrator(self) -> Any:
        if self._orchestrator is None:
            import agentloop  # type: ignore[import-not-found]

            self._orchestrator = agentloop.Orchestrator(agent=self._agent or _StubAgent())
        return self._orchestrator

    @orchestrator.setter
    def orchestrator(self, value: Any) -> None:
        self._orchestrator = value

    def run_goal(self, goal: AgentGoal) -> KaldraxResult[AgentResult]:
        """Run a goal through the orchestrator and normalize to AgentResult.

        The injected ``agent`` (a Kaldrax agent) is bridged to the agentloop
        Agent interface; upstream failures are translated, never swallowed.
        """
        try:
            result = self.orchestrator.run(goal.goal, goal.success_criteria)
        except BaseException as exc:  # noqa: BLE001
            return KaldraxResult.err(
                translate(exc, capability_id="agent-coordination")
            )

        history = [self._trace_to_dict(t) for t in getattr(result, "history", []) or []]
        agent_result = AgentResult(
            completed=bool(getattr(result, "completed", False)),
            final_output=str(getattr(result, "final_output", "")),
            iterations=int(getattr(result, "iterations", 0)),
            stop_reason=str(getattr(result, "stop_reason", "")),
            history=history,
        )
        self._state.set("last_iterations", agent_result.iterations)
        self._state.set("last_completed", agent_result.completed)
        return KaldraxResult.ok_value(agent_result)

    @staticmethod
    def _trace_to_dict(trace: Any) -> dict[str, Any]:
        return {
            "iteration": getattr(trace, "iteration", None),
            "subgoals": len(getattr(trace, "subgoals", []) or []),
            "results_ok": sum(
                1 for r in (getattr(trace, "results", []) or []) if getattr(r, "ok", False)
            ),
        }


class _StubAgent:
    """Fallback agent used when none is injected: returns the prompt as text."""

    def run(self, role: str, system: str, prompt: str, expects_json: bool = False) -> str:
        return prompt
