"""Adapter for the bounded-execution capability (tenacity).

Maps the real tenacity Retrying surface (read from
kaldrax-composed/third_party/bounded-execution/tenacity/__init__.py at pinned
commit 72a0d432) onto the Kaldrax RetryPolicy/ExecutionResult contracts.

Upstream interface surface (verified against source):
    Retrying(sleep, stop, wait, retry, before, after, before_sleep, reraise,
             retry_error_cls, retry_error_callback, name, enabled)
    Retrying.__call__(fn, *args, **kwargs) -> WrappedFnReturnT
    retry(stop=stop_never, wait=wait_none(), retry=retry_if_exception_type(),
          ...) -> decorator
    stop_after_attempt(max), stop_after_delay(delay), stop_never
    wait_fixed(fixed), wait_none(), wait_exponential(...)
    retry_if_exception_type(exc), retry_always, retry_never
    RetryError.last_attempt / .reraise(); TryAgain sentinel

The upstream handle (a tenacity Retrying instance) is injected through the
constructor so the adapter is injectable and testable without tenacity installed.
tenacity is never imported at module import time.
"""

from __future__ import annotations

from typing import Any, Callable, Optional

from error_propagation import UpstreamError, translate
from shared_contracts import ExecutionResult, KaldraxResult, RetryPolicy
from state_management import CapabilityState, StateStore

# Ground-truth upstream interface, read from the acquired tenacity source. The
# contract test fails closed if this diverges from what the adapter calls.
UPSTREAM_INTERFACE_SPEC: dict[str, str] = {
    "Retrying.__init__": "(sleep, stop, wait, retry, before, after, "
    "before_sleep, reraise, retry_error_cls, retry_error_callback, name, enabled)",
    "Retrying.__call__": "(fn, *args, **kwargs) -> WrappedFnReturnT",
    "stop_after_attempt": "(max_attempts) -> StopBaseT",
    "wait_fixed": "(fixed) -> WaitBaseT",
    "retry_if_exception_type": "(exc) -> RetryBaseT",
    "RetryError": "last_attempt (Future), .reraise()",
    "TryAgain": "sentinel exception",
}


class BoundedExecutionAdapter:
    """Execute a callable under a bounded retry policy via tenacity."""

    def __init__(
        self,
        retrying: Any = None,
        *,
        state: Optional[CapabilityState] = None,
        store: Optional[StateStore] = None,
        correlation_id: str = "bounded-execution",
    ) -> None:
        self._retrying = retrying
        self._state = state or CapabilityState(store or StateStore(), "bounded-execution", correlation_id)

    @property
    def retrying(self) -> Any:
        if self._retrying is None:
            import tenacity  # type: ignore[import-not-found]

            self._retrying = tenacity.Retrying()
        return self._retrying

    @retrying.setter
    def retrying(self, value: Any) -> None:
        self._retrying = value

    def run(self, fn: Callable[[], Any], policy: RetryPolicy) -> KaldraxResult[ExecutionResult]:
        """Run ``fn`` with retries bounded by ``policy``.

        Returns an ExecutionResult on success, or a KaldraxResult wrapping an
        UpstreamError if tenacity exhausts its attempts. Upstream errors are
        translated, never swallowed. When a Retrying handle was injected it is
        used directly (no tenacity import); otherwise strategies are built from
        the policy via tenacity.
        """
        if self._retrying is not None:
            retrying = self._retrying
        else:
            stop = self._stop_strategy(policy)
            wait = self._wait_strategy(policy)
            retry = self._retry_strategy(policy)
            retrying = self._build_retrying(stop, wait, retry, policy.reraise)

        attempts = 0
        slept = 0.0
        try:
            output = retrying(fn)
        except BaseException as exc:  # noqa: BLE001
            return KaldraxResult.err(
                translate(exc, capability_id="bounded-execution")
            )

        stats = getattr(retrying, "statistics", {}) or {}
        attempts = int(stats.get("attempt_number", 1))
        slept = float(stats.get("idle_for", 0.0))
        completed = True

        result = ExecutionResult(
            output=output, attempts=attempts, slept_seconds=slept, completed=completed
        )
        self._state.set("last_attempts", attempts)
        self._state.set("last_completed", completed)
        return KaldraxResult.ok_value(result)

    def _stop_strategy(self, policy: RetryPolicy) -> Any:
        tenacity = self._import_tenacity()
        return tenacity.stop_after_attempt(max(1, policy.max_attempts))

    def _wait_strategy(self, policy: RetryPolicy) -> Any:
        tenacity = self._import_tenacity()
        return tenacity.wait_fixed(policy.wait_fixed_seconds)

    def _retry_strategy(self, policy: RetryPolicy) -> Any:
        tenacity = self._import_tenacity()
        return tenacity.retry_if_exception_type(tuple(policy.retry_on))

    def _build_retrying(self, stop: Any, wait: Any, retry: Any, reraise: bool) -> Any:
        tenacity = self._import_tenacity()
        return tenacity.Retrying(stop=stop, wait=wait, retry=retry, reraise=reraise)

    def _import_tenacity(self) -> Any:
        import tenacity  # type: ignore[import-not-found]

        return tenacity

    def close(self) -> None:
        self._state = None  # type: ignore[assignment]
