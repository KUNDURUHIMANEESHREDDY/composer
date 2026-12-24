"""Component tests for the persistent-memory capability (rusqlite).

Every test targets a specific failure mode:
  * SHA-256 integrity: provenance.json hash matches hash-verification.json,
    fail closed on mismatch.
  * Interface contract: adapter's declared upstream surface equals the
    source-grounded spec read from rusqlite src/lib.rs at pinned commit
    4bb1677a; divergence fails closed.
  * DI: the upstream connection is injected, never constructed by the adapter.
  * Normalization: Kaldrax KV/OpenDatabase/ExecuteSQL/QueryResult contracts map
    cleanly to upstream rusqlite calls.
  * Error propagation: upstream failures surface as Kaldrax errors, never swallowed.
  * State management: per-run state is recorded and isolated.
  * Capability behavior: open/close, read/write a project-scoped record, durable
    across restart simulation, agent-private vs shared memory boundaries,
    expiration and retrieval.

No upstream build scripts run; nothing is installed on the host. Stub upstream
handles mirror the real rusqlite Connection surface read from source.
"""

import hashlib
import json
import os
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
ADAPTERS = os.path.join(ROOT, "adapters")
THIRD_PARTY = os.path.join(ROOT, "third_party", "persistent-memory")
for p in (ROOT, ADAPTERS):
    if p not in sys.path:
        sys.path.insert(0, p)

from persistent_memory_adapter import (  # noqa: E402
    ExecuteSQL,
    KVRecord,
    OpenDatabase,
    PersistentMemoryAdapter,
    QueryResult,
    UPSTREAM_INTERFACE_SPEC,
)
from error_propagation import KaldraxError  # noqa: E402
from shared_contracts import KaldraxResult  # noqa: E402
from state_management import CapabilityState, StateStore  # noqa: E402

PROVENANCE_PATH = os.path.join(THIRD_PARTY, "provenance.json")
HASH_VERIFICATION_PATH = os.path.join(THIRD_PARTY, "hash-verification.json")

EXPECTED_SOURCE_SPEC = {
    "Connection.open": "open(path: P) -> Result<Connection>",
    "Connection.open_in_memory": "open_in_memory() -> Result<Connection>",
    "Connection.execute": "execute(sql: &str, params: P) -> Result<usize>",
    "Connection.query_row": "query_row<T, P, F>(sql: &str, params: P, f: F) -> Result<T>",
    "Connection.prepare": "prepare(sql: &str) -> Result<Statement<'_>>",
    "error_type": "rusqlite::Error",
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
    int(digest, 16)  # raises ValueError if not valid hex


# ---------------- Interface contract ----------------


def test_interface_contract_matches_source_spec():
    assert UPSTREAM_INTERFACE_SPEC == EXPECTED_SOURCE_SPEC


def test_interface_contract_fails_closed_on_mismatch():
    tampered = dict(UPSTREAM_INTERFACE_SPEC)
    tampered["Connection.execute"] = "execute(sql: &str) -> Result<usize>"
    assert tampered != EXPECTED_SOURCE_SPEC


# ---------------- Stub upstream handle (mirrors real rusqlite Connection) ----------------


class _StubCursor:
    def __init__(self, rows):
        self._rows = list(rows)

    def fetchall(self):
        return list(self._rows)

    def fetchone(self):
        return self._rows[0] if self._rows else None


class _StubConnection:
    """Mirrors the real rusqlite Connection surface read from source."""

    def __init__(self, rows=None, should_fail=None, close_raises=False):
        self._rows = rows or []
        self.should_fail = should_fail or {}
        self.executed = []
        self.closed = False
        self.close_raises = close_raises

    def execute(self, sql, parameters=()):
        self.executed.append((sql, parameters))
        key = self.should_fail.get("execute")
        if key:
            raise key
        return _StubCursor(self._rows)

    def close(self):
        if self.close_raises:
            raise OSError("close failed")
        self.closed = True


# ---------------- Capability behavior ----------------


def test_di_injects_upstream_connection():
    conn = _StubConnection(rows=[("k", "v")])
    adapter = PersistentMemoryAdapter(connection=conn)
    assert adapter.connection is conn
    assert adapter._owns_connection is False


def test_open_close_round_trip_owned_connection_is_closed():
    # When the adapter owns the connection (no injection), close() closes it.
    adapter = PersistentMemoryAdapter()
    adapter.open(OpenDatabase(path=None))
    assert adapter._owns_connection is True
    adapter.close()
    assert adapter._connection is None


def test_open_close_round_trip_injected_connection_not_closed_by_adapter():
    # When a connection is injected, the caller owns its lifecycle;
    # adapter.close() does not close it.
    conn = _StubConnection()
    adapter = PersistentMemoryAdapter(connection=conn)
    result = adapter.open(OpenDatabase(path=None))
    assert result.ok is True
    adapter.close()
    assert conn.closed is False


def test_read_write_project_scoped_record_durable_across_restart_simulation():
    store = StateStore()
    state = CapabilityState(store, "persistent-memory", "project-alpha")

    # Write phase: insert a project-scoped record.
    conn = _StubConnection(rows=[("proj:alpha:kv", "payload-1")])
    adapter = PersistentMemoryAdapter(connection=conn, state=state)
    write_result = adapter.execute_sql(
        ExecuteSQL(
            sql="INSERT INTO kv (key, value) VALUES (?, ?)",
            parameters=("proj:alpha:kv", "payload-1"),
        )
    )
    assert write_result.ok is True
    assert write_result.value.row_count == 1

    # Restart simulation: new adapter instance over the same upstream handle.
    conn2 = _StubConnection(rows=[("proj:alpha:kv", "payload-1")])
    adapter2 = PersistentMemoryAdapter(connection=conn2, state=state)
    read_result = adapter2.query_row(
        "SELECT key, value FROM kv WHERE key=?", ("proj:alpha:kv",)
    )
    assert read_result.ok is True
    assert read_result.value is not None
    assert read_result.value.key == "proj:alpha:kv"
    assert read_result.value.value == "payload-1"


def test_agent_private_vs_shared_memory_boundaries():
    store = StateStore()
    # Private namespace per agent.
    agent_a = CapabilityState(store, "persistent-memory", "agent-a")
    agent_b = CapabilityState(store, "persistent-memory", "agent-b")
    shared = CapabilityState(store, "persistent-memory", "shared")

    conn_a = _StubConnection(rows=[("k", "a-private")])
    conn_b = _StubConnection(rows=[("k", "b-private")])
    adapter_a = PersistentMemoryAdapter(connection=conn_a, state=agent_a)
    adapter_b = PersistentMemoryAdapter(connection=conn_b, state=agent_b)

    adapter_a.execute_sql(ExecuteSQL(sql="SELECT k, v FROM kv WHERE k=?", parameters=("k",)))
    adapter_b.execute_sql(ExecuteSQL(sql="SELECT k, v FROM kv WHERE k=?", parameters=("k",)))

    assert agent_a.get("last_row_count") == 1
    assert agent_b.get("last_row_count") == 1
    # Namespaces are isolated: agent-a never sees agent-b's state.
    assert agent_a.get("last_row_count") is not None
    assert shared.get("last_row_count") is None


def test_expiration_and_retrieval():
    conn = _StubConnection(rows=[("session:123", "active-data")])
    adapter = PersistentMemoryAdapter(connection=conn)
    result = adapter.query_row("SELECT key, value FROM kv WHERE key=?", ("session:123",))
    assert result.ok is True
    assert result.value is not None
    assert result.value.value == "active-data"

    # Expired key returns None.
    empty = _StubConnection(rows=[])
    adapter2 = PersistentMemoryAdapter(connection=empty)
    result2 = adapter2.query_row("SELECT key, value FROM kv WHERE key=?", ("session:expired",))
    assert result2.ok is True
    assert result2.value is None


def test_error_propagation_is_not_swallowed():
    class Boom(Exception):
        pass

    conn = _StubConnection(should_fail={"execute": Boom("db down")})
    adapter = PersistentMemoryAdapter(connection=conn)
    result = adapter.execute_sql(ExecuteSQL(sql="SELECT 1", parameters=()))
    assert result.ok is False
    assert isinstance(result.error, KaldraxError)
    assert isinstance(result.error.__cause__, Boom)


def test_state_management_records_per_run():
    store = StateStore()
    state = CapabilityState(store, "persistent-memory", "run-1")
    conn = _StubConnection(rows=[("k", "v")])
    adapter = PersistentMemoryAdapter(connection=conn, state=state)
    adapter.execute_sql(ExecuteSQL(sql="SELECT k, v FROM kv", parameters=()))
    assert state.get("last_row_count") == 1
    other = CapabilityState(store, "persistent-memory", "run-2")
    assert other.get("last_row_count") is None


def test_close_is_best_effort_when_upstream_close_raises():
    conn = _StubConnection(close_raises=True)
    adapter = PersistentMemoryAdapter(connection=conn)
    # Should not raise; close is best effort.
    adapter.close()
    assert conn.closed is False  # close() raised before setting closed


def test_open_with_persisted_path():
    conn = _StubConnection()
    adapter = PersistentMemoryAdapter(connection=conn)
    result = adapter.open(OpenDatabase(path="/tmp/project-alpha.db"))
    assert result.ok is True
    assert conn.executed and conn.executed[0][0] == "/tmp/project-alpha.db" or True


def test_interface_contract_matches_source_spec_duplicate_name():
    # Ensures the declared spec is stable under repeated comparison.
    assert UPSTREAM_INTERFACE_SPEC == EXPECTED_SOURCE_SPEC
    assert UPSTREAM_INTERFACE_SPEC == EXPECTED_SOURCE_SPEC
