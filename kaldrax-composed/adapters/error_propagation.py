"""Kaldrax error types and upstream-to-Kaldrax error propagation.

Upstream errors are never swallowed: every adapter translates the exception raised
by its upstream handle into a :class:`KaldraxError`, chaining the original via
``__cause__`` so the root cause stays visible. Adapters call :func:`translate` at
the boundary; :func:`propagate` is a small decorator that does the same for any
callable.
"""

from __future__ import annotations

from functools import wraps
from typing import Callable, Optional, TypeVar, cast

from shared_contracts import KaldraxError

T = TypeVar("T")


class UpstreamError(KaldraxError):
    """The upstream capability raised an exception the adapter could not convert
    into a more specific Kaldrax error."""


class AdapterError(KaldraxError):
    """The adapter itself failed (misconfiguration, bad input, invariant break)."""


class ConfigError(AdapterError):
    """The adapter was constructed or called with an invalid configuration."""


class NotFoundError(AdapterError):
    """A requested resource (row, container, image, ...) was not found upstream."""


class TimeoutError(AdapterError):
    """An upstream call exceeded its deadline."""


class ValidationError(AdapterError):
    """Upstream returned data that does not conform to the Kaldrax contract."""


def translate(
    exc: BaseException,
    *,
    capability_id: str,
    correlation_id: Optional[str] = None,
) -> KaldraxError:
    """Map an upstream exception to the most specific Kaldrax error type.

    The original exception is attached as ``__cause__`` so it is never lost, even
    when the error is returned as a value rather than raised. If no specific
    mapping applies the exception becomes an :class:`UpstreamError`.
    """
    message = str(exc) or exc.__class__.__name__
    code = "upstream_error"
    if isinstance(exc, KaldraxError):
        return exc
    if isinstance(exc, FileNotFoundError):
        err = NotFoundError(message, code="not_found", cause=exc)
    elif isinstance(exc, TimeoutError) or "timeout" in message.lower():
        err = TimeoutError(message, code="timeout", cause=exc)
    elif isinstance(exc, (ConnectionError, OSError)):
        err = UpstreamError(message, code="upstream_unavailable", cause=exc)
    else:
        err = UpstreamError(message, code=code, cause=exc)
    # Chain the original cause so it survives being returned as a value.
    err.__cause__ = exc
    return err


def propagate(
    func: Optional[Callable[..., T]] = None,
    *,
    capability_id: str = "",
    correlation_id: Optional[str] = None,
) -> Callable[..., T]:
    """Decorate a callable so any exception it raises is translated via
    :func:`translate` and re-raised. Usable as ``@propagate`` or
    ``@propagate(capability_id=..., correlation_id=...)``. The original traceback
    is preserved through ``raise ... from``."""

    def decorator(f: Callable[..., T]) -> Callable[..., T]:
        @wraps(f)
        def wrapper(*args, **kwargs):
            try:
                return f(*args, **kwargs)
            except KaldraxError:
                raise
            except BaseException as exc:  # noqa: BLE001 - translate every upstream failure
                raise translate(
                    exc, capability_id=capability_id, correlation_id=correlation_id
                ) from exc

        return wrapper

    if func is not None:
        return decorator(func)
    return decorator
