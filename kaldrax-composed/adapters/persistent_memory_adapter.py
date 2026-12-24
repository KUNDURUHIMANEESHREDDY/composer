"""Adapter for the persistent-memory capability (rusqlite).

Maps the real rusqlite Connection surface (read from
kaldrax-composed/third_party/persistent-memory/src/lib.rs at pinned commit
4bb1677a) onto the Kaldrax KV/OpenDatabase/ExecuteSQL/QueryResult contracts.

Upstream interface surface (verified against source):
    Connection.open(path: P) -> Result<Connection>
    Connection.open_in_memory() -> Result<Connection>
    Connection.execute(sql: &str, params: P) -> Result<usize>
    Connection.query_row<T, P, F>(sql: &str, params: P, f: F) -> Result<T>
    Connection.prepare(sql: &str) -> Result<Statement>
    Error type: rusqlite::Error

The upstream handle is injected through the constructor (defaulting to a lazy
real rusqlite import) so the adapter is injectable and testable without a
compiled rusqlite. rusqlite is never imported at module import time.
"""

from __future__ import annotations

from typing import Any, Callable, Optional

from error_propagation import AdapterError, translate
from shared_contracts import (
    ExecuteSQL,
    KVRecord,
    KaldraxResult,
    OpenDatabase,
    QueryResult,
)
from state_management import CapabilityState, StateStore

# Ground-truth upstream interface, read from the acquired rusqlite source.
# If this diverges from what the adapter actually calls, the contract test
# fails closed (see test_persistent_memory_adapter.py).
UPSTREAM_INTERFACE_SPEC: dict[str, str] = {
    "Connection.open": "open(path: P) -> Result<Connection>",
    "Connection.open_in_memory": "open_in_memory() -> Result<Connection>",
    "Connection.execute": "execute(sql: &str, params: P) -> Result<usize>",
    "Connection.query_row": "query_row<T, P, F>(sql: &str, params: P, f: F) -> Result<T>",
    "Connection.prepare": "prepare(sql: &str) -> Result<Statement<'_>>",
    "error_type": "rusqlite::Error",
}


class PersistentMemoryAdapter:
    """Wrap a rusqlite Connection behind the Kaldrax key/value contract."""

    def __init__(
        self,
        connection: Any = None,
        *,
        state: Optional[CapabilityState] = None,
        store: Optional[StateStore] = None,
        correlation_id: str = "persistent-memory",
    ) -> None:
        self._connection = connection
        self._owns_connection = connection is None
        self._state = state or CapabilityState(store or StateStore(), "persistent-memory", correlation_id)

    @property
    def connection(self) -> Any:
        if self._connection is None:
            import rusqlite  # type: ignore[import-not-found]

            self._connection = rusqlite.Connection.open_in_memory()
            self._owns_connection = True
        return self._connection

    @connection.setter
    def connection(self, value: Any) -> None:
        self._connection = value
        self._owns_connection = False

    def open(self, db: OpenDatabase) -> KaldraxResult[None]:
        """Open (or create) the database and store the handle.

        Uses the injected connection when one was supplied; otherwise lazily
        imports rusqlite and opens in-memory or at ``db.path``.
        """
        try:
            if self._connection is not None:
                conn = self.connection
            elif db.path is None:
                import rusqlite  # type: ignore[import-not-found]

                conn = rusqlite.Connection.open_in_memory()
                self.connection = conn
            else:
                import rusqlite  # type: ignore[import-not-found]

                conn = rusqlite.Connection.open(db.path)
                self.connection = conn
        except BaseException as exc:  # noqa: BLE001
            return KaldraxResult.err(
                translate(exc, capability_id="persistent-memory")
            )
        self._state.set("opened", True)
        return KaldraxResult.ok_value(None)

    def execute_sql(self, stmt: ExecuteSQL) -> KaldraxResult[QueryResult]:
        try:
            conn = self.connection
            cursor = conn.execute(stmt.sql, stmt.parameters)
            rows = cursor.fetchall()
        except BaseException as exc:  # noqa: BLE001
            return KaldraxResult.err(
                translate(exc, capability_id="persistent-memory")
            )
        records = [KVRecord(key=str(r[0]), value=str(r[1])) for r in rows]
        result = QueryResult(rows=records, row_count=len(records))
        self._state.set("last_row_count", result.row_count)
        return KaldraxResult.ok_value(result)

    def query_row(self, sql: str, parameters: tuple[Any, ...]) -> KaldraxResult[Optional[KVRecord]]:
        try:
            conn = self.connection
            row = conn.execute(sql, parameters).fetchone()
        except BaseException as exc:  # noqa: BLE001
            return KaldraxResult.err(
                translate(exc, capability_id="persistent-memory")
            )
        if row is None:
            return KaldraxResult.ok_value(None)
        record = KVRecord(key=str(row[0]), value=str(row[1]))
        return KaldraxResult.ok_value(record)

    def _rusqlite(self) -> Any:
        import rusqlite  # type: ignore[import-not-found]

        return rusqlite

    def close(self) -> None:
        if self._owns_connection and self._connection is not None:
            try:
                self._connection.close()
            except BaseException:  # noqa: BLE001 - close is best effort
                pass
            self._connection = None
            self._owns_connection = False
