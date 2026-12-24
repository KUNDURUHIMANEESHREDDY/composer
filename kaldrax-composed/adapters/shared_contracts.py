"""Kaldrax shared data contracts and dependency injection container.

These contracts are the canonical in-process schemas every capability adapter maps
its upstream interface to/from. They are intentionally dependency-free (standard
library only) so any capability can adopt them without pulling in an upstream
package. All contract dataclasses are frozen and slot-backed so they can be used
as cache keys and passed between capabilities without aliasing surprises.

The DI `Container` lets callers inject adapter instances (and their upstream
handles) rather than hardcoding construction, which keeps adapters swappable and
testable.
"""

from __future__ import annotations

from dataclasses import dataclass, field
from typing import Any, Callable, Generic, Optional, TypeVar

T = TypeVar("T")


@dataclass(frozen=True, slots=True)
class KaldraxResult(Generic[T]):
    """Outcome of a capability call: either a value or a structured error.

    Callers pattern-match on `ok`. On failure `error` carries a
    :class:`error_propagation.KaldraxError` and `value` is ``None``.
    """

    ok: bool
    value: Optional[T] = None
    error: Optional["KaldraxError"] = None

    @classmethod
    def ok_value(cls, value: T) -> "KaldraxResult[T]":
        return cls(ok=True, value=value)

    @classmethod
    def err(cls, error: "KaldraxError") -> "KaldraxResult[T]":
        return cls(ok=False, error=error)


@dataclass(frozen=True, slots=True)
class CapabilityRef:
    capability_id: str
    upstream_name: str
    upstream_repo: str
    commit_sha: str
    license: str
    sha256: str


@dataclass(frozen=True, slots=True)
class KVRecord:
    key: str
    value: str
    table: str = "kv"


@dataclass(frozen=True, slots=True)
class OpenDatabase:
    path: Optional[str] = None  # None => in-memory database


@dataclass(frozen=True, slots=True)
class QueryResult:
    rows: list[KVRecord] = field(default_factory=list)
    row_count: int = 0
    columns: list[str] = field(default_factory=list)


@dataclass(frozen=True, slots=True)
class ExecuteSQL:
    sql: str
    parameters: tuple[Any, ...] = field(default_factory=tuple)


@dataclass(frozen=True, slots=True)
class RetryPolicy:
    max_attempts: int = 3
    wait_fixed_seconds: float = 1.0
    retry_on: tuple[type[BaseException], ...] = (Exception,)
    reraise: bool = False


@dataclass(frozen=True, slots=True)
class ExecutionResult:
    output: Any
    attempts: int
    slept_seconds: float
    completed: bool


@dataclass(frozen=True, slots=True)
class AgentGoal:
    goal: str
    success_criteria: str = "Complete the goal as stated."


@dataclass(frozen=True, slots=True)
class AgentResult:
    completed: bool
    final_output: str
    iterations: int
    stop_reason: str
    history: list[Any] = field(default_factory=list)


@dataclass(frozen=True, slots=True)
class ParseSource:
    source: str
    language_name: str


@dataclass(frozen=True, slots=True)
class ParseResult:
    root_type: str
    root_start_byte: int
    root_end_byte: int
    child_count: int
    node_count: int


@dataclass(frozen=True, slots=True)
class CompletionRequest:
    model: str
    messages: list[dict[str, Any]] = field(default_factory=list)
    temperature: Optional[float] = None
    max_tokens: Optional[int] = None
    stream: bool = False


@dataclass(frozen=True, slots=True)
class CompletionResponse:
    text: str
    model: str
    raw: Any = None


@dataclass(frozen=True, slots=True)
class CLICommand:
    app: Any  # typer.Typer instance (typed structurally, not imported)
    args: tuple[str, ...] = field(default_factory=tuple)


@dataclass(frozen=True, slots=True)
class CLIResult:
    exit_code: int
    stdout: str
    stderr: str


@dataclass(frozen=True, slots=True)
class ContainerSpec:
    image: str
    command: tuple[str, ...] = field(default_factory=tuple)
    environment: dict[str, str] = field(default_factory=dict)


@dataclass(frozen=True, slots=True)
class ContainerResult:
    container_id: str
    status: str
    logs: str = ""


class Container:
    """Minimal dependency-injection container.

    Register factories by name and resolve instances. Factories may declare
    dependencies by name which are resolved recursively. Resolved instances are
    cached (singleton semantics) unless transient=True.
    """

    def __init__(self) -> None:
        self._factories: dict[str, Callable[["Container"], Any]] = {}
        self._instances: dict[str, Any] = {}
        self._transient: set[str] = set()

    def register(
        self,
        name: str,
        factory: Callable[["Container"], Any],
        *,
        transient: bool = False,
    ) -> None:
        """Register ``factory`` under ``name``. ``factory(container) -> instance``."""
        self._factories[name] = factory
        if transient:
            self._transient.add(name)
        else:
            self._transient.discard(name)
        # A new registration invalidates any cached instance.
        self._instances.pop(name, None)

    def resolve(self, name: str) -> Any:
        """Resolve and (unless transient) cache the instance bound to ``name``."""
        if name not in self._factories:
            raise KeyError(f"no dependency registered for {name!r}")
        if name not in self._transient and name in self._instances:
            return self._instances[name]
        instance = self._factories[name](self)
        if name not in self._transient:
            self._instances[name] = instance
        return instance

    def has(self, name: str) -> bool:
        return name in self._factories


class KaldraxError(Exception):
    """Base Kaldrax error. Kept here so shared_contracts can type results without
    importing error_propagation (avoids a circular import)."""

    def __init__(self, message: str, code: str = "kaldrax_error", cause: Optional[BaseException] = None) -> None:
        super().__init__(message)
        self.message = message
        self.code = code
        self.cause = cause

    def __str__(self) -> str:
        return f"[{self.code}] {self.message}"
