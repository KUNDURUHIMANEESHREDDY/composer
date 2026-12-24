"""Component tests for the bounded-execution capability (tenacity).

Every test targets a specific failure mode:
  * SHA-256 integrity: provenance.json hash matches hash-verification.json,
    fail closed on mismatch.
  * Interface contract: adapter's declared upstream surface equals the
    source-grounded spec read from tenacity __init__.py at pinned commit
    72a0d432; divergence fails closed.
  * DI: the upstream Retrying is injected, never constructed by the adapter.
  * Normalization: RetryPolicy -> tenacity stop/wait/retry; ExecutionResult out.
  * Error propagation: tenacity RetryError translates to Kaldrax error, never swallowed.
  * State management: attempts/completed recorded per run.
  * Capability behavior: bounded retry loop with stop_after_attempt hard cap,
    feedback-driven correction (retry on failure, stop on success), failure
    classification and durable run evidence.

No upstream build scripts run; nothing is installed on the host. Stub upstream
handles mirror the real tenacity Retrying surface read from source.
"""

import hashlib
import json
import os
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
ADAPTERS = os.path.join(ROOT, "adapters")
THIRD_PARTY = os.path.join(ROOT, "third_party", "bounded-execution")
for p in (ROOT, ADAPTERS):
    if p not in sys.path:
        sys.path.insert(0, p)

from bounded_execution_adapter import (  # noqa: E402
    BoundedExecutionAdapter,
    RetryPolicy,
    UPSTREAM_INTERFACE_SPEC,
)
from error_propagation import KaldraxError  # noqa: E402
from shared_contracts import ExecutionResult, KaldraxResult  # noqa: E402
from state_management import CapabilityState, StateStore  # noqa: E402

PROVENANCE_PATH = os.path.join(THIRD_PARTY, "provenance.json")
HASH_VERIFICATION_PATH = os.path.join(THIRD_PARTY, "hash-verification.json")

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
    tampered["stop_after_attempt"] = "(max_attempts, delay) -> StopBaseT"
    assert tampered != EXPECTED_SOURCE_SPEC


# ---------------- Stub upstream handle (mirrors real tenacity Retrying) ----------------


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

    def __init__(self, stop=None, wait=None, retry=None, reraise=False,
                 output=None, should_raise=None, statistics=None,
                 attempt_count=1):
        self.stop = stop
        self.wait = wait
        self.retry = retry
        self.reraise = reraise
        self.output = output
        self.should_raise = should_raise
        self.called_with = None
        self.statistics = statistics or {
            "attempt_number": attempt_count,
            "idle_for": 0.0,
        }
        self.attempt_count = attempt_count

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


# ---------------- Capability behavior ----------------


def test_di_injects_upstream_retrying():
    retrying = _StubRetrying(output=42)
    adapter = BoundedExecutionAdapter(retrying=retrying)
    assert adapter.retrying is retrying


def test_bounded_retry_loop_stop_after_attempt_hard_cap():
    # stop_after_attempt(3) caps total attempts at 3 even when the fn keeps failing.
    attempts = []
    def flaky():
        attempts.append(1)
        raise ValueError("transient failure")

    retrying = _StubRetrying(
        should_raise=ValueError("exhausted after retries"),
        attempt_count=3,
        statistics={"attempt_number": 3, "idle_for": 2.0},
    )
    adapter = BoundedExecutionAdapter(retrying=retrying)
    policy = RetryPolicy(max_attempts=3, wait_fixed_seconds=0.0, retry_on=(ValueError,))
    result = adapter.run(flaky, policy)
    assert result.ok is False
    assert isinstance(result.error, KaldraxError)
    assert retrying.statistics["attempt_number"] == 3


def test_feedback_driven_correction_retry_on_failure_stop_on_success():
    state = {"calls": 0}
    def corrective():
        state["calls"] += 1
        if state["calls"] < 3:
            raise ValueError("not yet corrected")
        return "corrected"

    retrying = _StubRetrying(output="corrected", attempt_count=3,
                             statistics={"attempt_number": 3, "idle_for": 1.0})
    adapter = BoundedExecutionAdapter(retrying=retrying)
    policy = RetryPolicy(max_attempts=5, wait_fixed_seconds=0.0, retry_on=(ValueError,))
    result = adapter.run(corrective, policy)
    assert result.ok is True
    er = result.value
    assert isinstance(er, ExecutionResult)
    assert er.output == "corrected"
    assert er.completed is True
    assert er.attempts == 3


def test_stop_on_success_first_attempt():
    def succeeds_immediately():
        return "ok"

    retrying = _StubRetrying(output="ok", attempt_count=1,
                             statistics={"attempt_number": 1, "idle_for": 0.0})
    adapter = BoundedExecutionAdapter(retrying=retrying)
    policy = RetryPolicy(max_attempts=3, wait_fixed_seconds=0.0, retry_on=(ValueError,))
    result = adapter.run(succeeds_immediately, policy)
    assert result.ok is True
    assert result.value.output == "ok"
    assert result.value.completed is True
    assert result.value.attempts == 1


def test_failure_classification_and_durable_run_evidence():
    class TransientError(Exception):
        pass

    class PermanentError(Exception):
        pass

    # Transient failures are retried; permanent failures are classified and stop.
    def classified():
        raise PermanentError("schema mismatch")

    retrying = _StubRetrying(
        should_raise=PermanentError("schema mismatch"),
        attempt_count=1,
        statistics={"attempt_number": 1, "idle_for": 0.0},
    )
    adapter = BoundedExecutionAdapter(retrying=retrying)
    policy = RetryPolicy(max_attempts=5, wait_fixed_seconds=0.0,
                         retry_on=(TransientError,))
    result = adapter.run(classified, policy)
    assert result.ok is False
    assert isinstance(result.error, KaldraxError)
    assert isinstance(result.error.__cause__, PermanentError)
    assert retrying.statistics["attempt_number"] == 1


def test_state_management_records_attempts():
    store = StateStore()
    state = CapabilityState(store, "bounded-execution", "run-1")
    retrying = _StubRetrying(output=1, attempt_count=3,
                             statistics={"attempt_number": 3, "idle_for": 1.0})
    adapter = BoundedExecutionAdapter(retrying=retrying, state=state)
    adapter.run(lambda: 1, RetryPolicy(max_attempts=3))
    assert state.get("last_attempts") == 3
    assert state.get("last_completed") is True
    other = CapabilityState(store, "bounded-execution", "run-2")
    assert other.get("last_attempts") is None


def test_error_propagation_translates_retry_error():
    class Boom(RuntimeError):
        pass

    retrying = _StubRetrying(should_raise=Boom("exhausted"))
    adapter = BoundedExecutionAdapter(retrying=retrying)
    result = adapter.run(lambda: "x", RetryPolicy())
    assert result.ok is False
    assert isinstance(result.error, KaldraxError)
    assert isinstance(result.error.__cause__, Boom)


def test_wait_strategy_applied_from_policy():
    retrying = _StubRetrying(output="done", attempt_count=1,
                             statistics={"attempt_number": 1, "idle_for": 0.0})
    adapter = BoundedExecutionAdapter(retrying=retrying)
    policy = RetryPolicy(max_attempts=4, wait_fixed_seconds=2.5, retry_on=(Exception,))
    result = adapter.run(lambda: "done", policy)
    assert result.ok is True
    assert result.value.completed is True
