"""Per-capability state management primitives.

State is held where it belongs: a :class:`StateStore` is a thread-safe, namespace
isolated key/value store so one capability never observes another's state, and a
:class:`RunContext` groups state under a single correlation id for the lifetime of
a run. Both are injected into adapters (never globals) so each capability owns its
state and project/agent boundaries are respected.
"""

from __future__ import annotations

import threading
from dataclasses import dataclass, field
from typing import Any, Optional


@dataclass
class RunContext:
    """Run-scoped state bucket for a single capability invocation.

    ``correlation_id`` ties every state write to a run so state can be inspected or
    rolled back later. ``metadata`` holds caller-supplied context that does not
    belong in the capability contract.
    """

    correlation_id: str
    metadata: dict[str, Any] = field(default_factory=dict)
    # Free-form scratch space owned by the owning capability only.
    scratch: dict[str, Any] = field(default_factory=dict)


class StateStore:
    """Thread-safe, namespace-isolated key/value state store.

    Each capability works under its own ``namespace`` so cross-capability state
    leakage is impossible by construction. Writes and reads are guarded by a lock
    because adapters may run on multiple threads (e.g. tenacity retries or
    agentloop parallel fan-out).
    """

    def __init__(self) -> None:
        self._buckets: dict[str, dict[str, Any]] = {}
        self._lock = threading.Lock()

    def _bucket(self, namespace: str) -> dict[str, Any]:
        with self._lock:
            return self._buckets.setdefault(namespace, {})

    def get(self, namespace: str, key: str, default: Any = None) -> Any:
        with self._lock:
            return self._buckets.get(namespace, {}).get(key, default)

    def set(self, namespace: str, key: str, value: Any) -> None:
        with self._lock:
            self._buckets.setdefault(namespace, {})[key] = value

    def delete(self, namespace: str, key: str) -> None:
        with self._lock:
            self._buckets.get(namespace, {}).pop(key, None)

    def clear_namespace(self, namespace: str) -> None:
        with self._lock:
            self._buckets.pop(namespace, None)

    def namespaces(self) -> list[str]:
        with self._lock:
            return sorted(self._buckets.keys())


class CapabilityState:
    """Convenience view over a :class:`StateStore` for one capability + run.

    All reads/writes are scoped to ``namespace``/``correlation_id`` so two runs of
    the same capability never collide, and two capabilities never see each other's
    state.
    """

    def __init__(
        self,
        store: StateStore,
        namespace: str,
        correlation_id: str,
    ) -> None:
        self._store = store
        self._namespace = namespace
        self._correlation_id = correlation_id

    def _key(self, key: str) -> str:
        return f"{self._correlation_id}:{key}"

    def get(self, key: str, default: Any = None) -> Any:
        return self._store.get(self._namespace, self._key(key), default)

    def set(self, key: str, value: Any) -> None:
        self._store.set(self._namespace, self._key(key), value)

    def delete(self, key: str) -> None:
        self._store.delete(self._namespace, self._key(key))

    def snapshot(self) -> dict[str, Any]:
        with self._store._lock:
            bucket = self._store._buckets.get(self._namespace, {})
            return {
                k[len(self._key("")) :]: v
                for k, v in bucket.items()
                if k.startswith(self._key(""))
            }
