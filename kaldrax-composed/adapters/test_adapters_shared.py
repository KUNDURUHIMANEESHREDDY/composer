"""Contract tests for the shared Kaldrax modules: data contracts, DI container,
error propagation, and state management.

Failure modes covered:
  * Contracts are frozen (can't be mutated after construction).
  * DI container resolves singletons, transients, and raises on unknown names.
  * Error propagation maps upstream exceptions to Kaldrax error types and chains
    the original cause (never swallowed).
  * State store isolates namespaces and per-run correlation ids.
"""

import builtins

from error_propagation import (
    AdapterError,
    ConfigError,
    NotFoundError,
    TimeoutError,
    UpstreamError,
    propagate,
    translate,
)
from shared_contracts import CapabilityRef, Container, KaldraxError, KaldraxResult
from state_management import CapabilityState, RunContext, StateStore


# ---------------- shared_contracts ----------------


def test_kaldrax_result_ok_and_err():
    ok = KaldraxResult.ok_value(42)
    assert ok.ok is True and ok.value == 42 and ok.error is None
    err = KaldraxResult.err(UpstreamError("boom"))
    assert err.ok is False and err.value is None and isinstance(err.error, UpstreamError)


def test_contracts_are_frozen():
    ref = CapabilityRef(
        capability_id="x", upstream_name="y", upstream_repo="r",
        commit_sha="abc", license="MIT", sha256="123",
    )
    try:
        ref.capability_id = "mutated"
    except Exception:
        pass
    else:
        raise AssertionError("contract dataclass should be frozen")


def test_container_register_and_resolve_singleton():
    container = Container()
    container.register("db", lambda c: object())
    first = container.resolve("db")
    second = container.resolve("db")
    assert first is second


def test_container_transient_resolves_new_instance_each_time():
    container = Container()
    container.register("srv", lambda c: object(), transient=True)
    assert container.resolve("srv") is not container.resolve("srv")


def test_container_resolve_unknown_raises():
    container = Container()
    try:
        container.resolve("nope")
    except KeyError:
        pass
    else:
        raise AssertionError("unknown dependency should raise KeyError")


def test_container_has():
    container = Container()
    assert container.has("absent") is False
    container.register("a", lambda c: 1)
    assert container.has("a") is True


# ---------------- error_propagation ----------------


def test_translate_maps_file_not_found_to_not_found_error():
    exc = FileNotFoundError("missing.db")
    err = translate(exc, capability_id="persistent-memory", correlation_id="c1")
    assert isinstance(err, NotFoundError)
    assert err.__cause__ is exc


def test_translate_maps_timeout_to_timeout_error():
    # Real upstream timeouts are not Kaldrax errors; use a builtin so the
    # message-based mapping path is exercised and the cause is chained.
    exc = builtins.TimeoutError("request timeout")
    err = translate(exc, capability_id="bounded-execution", correlation_id="c1")
    assert isinstance(err, TimeoutError)
    assert err.__cause__ is exc


def test_translate_maps_generic_to_upstream_error():
    exc = RuntimeError("weird failure")
    err = translate(exc, capability_id="provider-adapters", correlation_id="c1")
    assert isinstance(err, UpstreamError)
    assert err.__cause__ is exc


def test_translate_preserves_existing_kaldrax_error():
    err = AdapterError("already kaldrax")
    assert translate(err, capability_id="x") is err


def test_propagate_translates_exceptions():
    @propagate(capability_id="local-cli", correlation_id="c1")
    def fn():
        raise FileNotFoundError("no such command")

    try:
        fn()
    except NotFoundError as err:
        assert err.__cause__ is not None
    else:
        raise AssertionError("propagate should translate")


def test_propagate_lets_kaldrax_errors_pass_through():
    @propagate(capability_id="x", correlation_id="c1")
    def fn():
        raise ConfigError("bad config")

    try:
        fn()
    except ConfigError:
        pass
    else:
        raise AssertionError("kaldrax errors should re-raise unchanged")


# ---------------- state_management ----------------


def test_state_store_isolates_namespaces():
    store = StateStore()
    store.set("persistent-memory", "key", "value-a")
    store.set("bounded-execution", "key", "value-b")
    assert store.get("persistent-memory", "key") == "value-a"
    assert store.get("bounded-execution", "key") == "value-b"


def test_state_store_get_default_and_delete():
    store = StateStore()
    assert store.get("ns", "missing", default="d") == "d"
    store.set("ns", "k", 1)
    store.delete("ns", "k")
    assert store.get("ns", "k") is None


def test_state_store_clear_namespace():
    store = StateStore()
    store.set("ns", "a", 1)
    store.set("ns", "b", 2)
    store.clear_namespace("ns")
    assert store.get("ns", "a") is None
    assert store.get("ns", "b") is None


def test_capability_state_is_per_run_and_namespaced():
    store = StateStore()
    s1 = CapabilityState(store, "persistent-memory", "run-1")
    s2 = CapabilityState(store, "persistent-memory", "run-2")
    s1.set("counter", 1)
    s2.set("counter", 2)
    assert s1.get("counter") == 1
    assert s2.get("counter") == 2
    assert s1.snapshot() == {"counter": 1}
    assert s2.snapshot() == {"counter": 2}


def test_run_context_carries_correlation_and_metadata():
    ctx = RunContext(correlation_id="c1", metadata={"user": "alice"})
    assert ctx.correlation_id == "c1"
    assert ctx.metadata["user"] == "alice"
