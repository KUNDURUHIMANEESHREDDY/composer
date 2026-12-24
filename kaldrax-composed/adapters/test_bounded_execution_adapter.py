"""Contract tests for the bounded-execution (tenacity) adapter.

Failure modes covered:
  * DI: upstream Retrying injected, never constructed by the adapter.
  * Normalization: RetryPolicy -> tenacity stop/wait/retry; ExecutionResult out.
  * Error propagation: tenacity RetryError translates to Kaldrax error.
  * State management: attempts/completed recorded per run.
  * Interface contract: declared upstream surface == source-grounded spec
    (fail closed).
"""

from bounded_execution_adapter import (
    BoundedExecutionAdapter,
    RetryPolicy,
    UPSTREAM_INTERFACE_SPEC,
)
from error_propagation import KaldraxError, UpstreamError
from state_management import CapabilityState, StateStore

EXPECTED_SOURCE_SPEC = {
    "Retrying.__init__": "(sleep, stop, wait, retry, before, after, "
    "before_sleep, reraise, retry_error_cls, retry_error_callback, name, enabled)",
    "Retrying.__call__": "(fn, *args, **kwargs) -> WrappedFnReturnT",
    "stop_after_attempt": "(max_attempts) -> StopBaseT",
    "wait_fixed": "(fixed) -> WaitBaseT",
    "retry_if_exception_type": "(exc) -> RetryBaseT",
    "RetryError": "last_attempt (Future), .reraise()",
    "TryAgain": "sentinel exception",
}


class _StubFuture:
    def __init__(self, failed=False, exception=None, result=None):
        self._failed = failed
        self._exception = exception
        self._result = result

    @property
    def failed(self):
        return self._failed

    def exception(self):
        return self._exception

    def result(self):
        return self._result


class _StubRetrying:
    """Mirrors the real tenacity Retrying surface read from source."""

    def __init__(self, stop=None, wait=None, retry=None, reraise=False, output=None, should_raise=None):
        self.stop = stop
        self.wait = wait
        self.retry = retry
        self.reraise = reraise
        self.output = output
        self.should_raise = should_raise
        self.called_with = None
        self.statistics = {"attempt_number": 1, "idle_for": 0.0}

    def __call__(self, fn, *args, **kwargs):
        self.called_with = (fn, args, kwargs)
        if self.should_raise is not None:
            raise self.should_raise
        return self.output


class _StubTenacity:
    def __init__(self, retrying_cls):
        self.Retrying = retrying_cls
        self.stop_after_attempt = lambda max_attempts: f"stop:{max_attempts}"
        self.wait_fixed = lambda fixed: f"wait:{fixed}"
        self.retry_if_exception_type = lambda exc: f"retry:{exc}"


def test_di_injects_upstream_retrying():
    retrying = _StubRetrying(output=42)
    adapter = BoundedExecutionAdapter(retrying=retrying)
    assert adapter.retrying is retrying


def test_normalizes_policy_and_result():
    retrying = _StubRetrying(output="done")
    adapter = BoundedExecutionAdapter(retrying=retrying)
    policy = RetryPolicy(max_attempts=5, wait_fixed_seconds=2.0, retry_on=(ValueError,))
    result = adapter.run(lambda: "done", policy)
    assert result.ok is True
    er = result.value
    assert isinstance(er, __import__("shared_contracts", fromlist=["ExecutionResult"]).ExecutionResult)
    assert er.output == "done"
    assert er.completed is True
    assert er.attempts == 1


def test_error_propagation_translates_retry_error():
    class Boom(RuntimeError):
        pass

    retrying = _StubRetrying(should_raise=Boom("exhausted"))
    adapter = BoundedExecutionAdapter(retrying=retrying)
    result = adapter.run(lambda: "x", RetryPolicy())
    assert result.ok is False
    assert isinstance(result.error, KaldraxError)
    assert isinstance(result.error.__cause__, Boom)


def test_state_management_records_attempts():
    store = StateStore()
    state = CapabilityState(store, "bounded-execution", "run-1")
    retrying = _StubRetrying(output=1)
    adapter = BoundedExecutionAdapter(retrying=retrying, state=state)
    adapter.run(lambda: 1, RetryPolicy(max_attempts=3))
    assert state.get("last_attempts") == 1
    assert state.get("last_completed") is True
    other = CapabilityState(store, "bounded-execution", "run-2")
    assert other.get("last_attempts") is None


def test_interface_contract_matches_source_spec():
    assert UPSTREAM_INTERFACE_SPEC == EXPECTED_SOURCE_SPEC
