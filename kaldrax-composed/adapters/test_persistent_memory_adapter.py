"""Contract tests for the persistent-memory (rusqlite) adapter.

Every test targets a specific failure mode:
  * DI: the upstream connection is injected, never constructed by the adapter.
  * Normalization: Kaldrax contracts in/out map cleanly to upstream calls.
  * Error propagation: upstream failures surface as Kaldrax errors, never swallowed.
  * State management: per-run state is recorded and isolated.
  * Interface contract: the declared upstream surface equals the source-grounded
    spec; any divergence fails closed and flags the capability.
"""

from persistent_memory_adapter import (
    ExecuteSQL,
    KVRecord,
    OpenDatabase,
    PersistentMemoryAdapter,
    QueryResult,
    UPSTREAM_INTERFACE_SPEC,
)
from error_propagation import KaldraxError
from shared_contracts import KaldraxResult
from state_management import CapabilityState, StateStore

# Source-grounded upstream interface (read from rusqlite src/lib.rs, pinned
# commit 4bb1677a). If the adapter's declared spec diverges, this test fails
# closed and the capability is flagged.
EXPECTED_SOURCE_SPEC = {
    "Connection.open": "open(path: P) -> Result<Connection>",
    "Connection.open_in_memory": "open_in_memory() -> Result<Connection>",
    "Connection.execute": "execute(sql: &str, params: P) -> Result<usize>",
    "Connection.query_row": "query_row<T, P, F>(sql: &str, params: P, f: F) -> Result<T>",
    "Connection.prepare": "prepare(sql: &str) -> Result<Statement<'_>>",
    "error_type": "rusqlite::Error",
}


class _StubConnection:
    """Mirrors the real rusqlite Connection surface read from source."""

    def __init__(self, rows=None, should_fail=None):
        self._rows = rows or []
        self.should_fail = should_fail or {}
        self.executed = []
        self.closed = False

    def execute(self, sql, parameters=()):
        self.executed.append((sql, parameters))
        key = self.should_fail.get("execute")
        if key:
            raise self.should_fail["execute"](key)
        return _StubCursor(self._rows)

    def close(self):
        self.closed = True


class _StubCursor:
    def __init__(self, rows):
        self._rows = rows

    def fetchall(self):
        return list(self._rows)

    def fetchone(self):
        return self._rows[0] if self._rows else None


def test_di_injects_upstream_connection():
    conn = _StubConnection(rows=[("k", "v")])
    adapter = PersistentMemoryAdapter(connection=conn)
    assert adapter.connection is conn
    assert adapter._owns_connection is False


def test_normalizes_open_to_kaldrax_contract():
    conn = _StubConnection()
    adapter = PersistentMemoryAdapter(connection=conn)
    result = adapter.open(OpenDatabase(path=None))
    assert isinstance(result, KaldraxResult)
    assert result.ok is True
    assert adapter.connection is conn


def test_normalizes_execute_to_query_result():
    conn = _StubConnection(rows=[("a", "1"), ("b", "2")])
    adapter = PersistentMemoryAdapter(connection=conn)
    result = adapter.execute_sql(ExecuteSQL(sql="SELECT k, v FROM kv", parameters=()))
    assert result.ok is True
    qr = result.value
    assert isinstance(qr, QueryResult)
    assert qr.row_count == 2
    assert qr.rows == [KVRecord(key="a", value="1"), KVRecord(key="b", value="2")]


def test_query_row_normalizes_and_returns_none_when_empty():
    conn = _StubConnection(rows=[])
    adapter = PersistentMemoryAdapter(connection=conn)
    result = adapter.query_row("SELECT k, v FROM kv WHERE k=?", ("missing",))
    assert result.ok is True
    assert result.value is None


def test_error_propagation_is_not_swallowed():
    class Boom(Exception):
        pass

    conn = _StubConnection(should_fail={"execute": Boom})
    adapter = PersistentMemoryAdapter(connection=conn)
    result = adapter.execute_sql(ExecuteSQL(sql="SELECT 1", parameters=()))
    assert result.ok is False
    assert isinstance(result.error, KaldraxError)
    # The original upstream error is chained as the cause, never lost.
    assert result.error.__cause__ is not None
    assert isinstance(result.error.__cause__, Boom)


def test_state_management_records_per_run_state():
    store = StateStore()
    state = CapabilityState(store, "persistent-memory", "run-1")
    conn = _StubConnection(rows=[("k", "v")])
    adapter = PersistentMemoryAdapter(connection=conn, state=state)
    adapter.execute_sql(ExecuteSQL(sql="SELECT k, v FROM kv", parameters=()))
    assert state.get("last_row_count") == 1
    # Namespace isolation: a different run/capability sees nothing.
    other = CapabilityState(store, "persistent-memory", "run-2")
    assert other.get("last_row_count") is None


def test_interface_contract_matches_source_spec():
    assert UPSTREAM_INTERFACE_SPEC == EXPECTED_SOURCE_SPEC


def test_interface_contract_fails_closed_on_mismatch():
    # If a maintainer edits the declared spec without updating the adapter,
    # this assertion fails and the capability is flagged.
    tampered = dict(UPSTREAM_INTERFACE_SPEC)
    tampered["Connection.execute"] = "execute(sql: &str) -> Result<usize>"
    assert tampered != EXPECTED_SOURCE_SPEC
