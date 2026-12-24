# Discovery Report — persistent-memory

Capability id: persistent-memory
Capability name: Persistent Memory (SQLite persistence)
Plan id: kaldrax-composed-build
Task id: t4
Wave: 3
Status: suitable candidate found
Discovery mode: read-only (no upstream build scripts executed)

## Candidate repository
- URL: https://github.com/rusqlite/rusqlite
- Exact commit SHA: 4bb1677afb1cbce971dc95cf396ace6c04bfd3b2 (HEAD, depth-1 clone)
- Source inspected: yes (README.md, LICENSE, Cargo.toml, src/, tests/, libsqlite3-sys/)
- Build scripts executed: no

## Relevant source modules
- src/lib.rs — crate root, `Connection`, `Result`, `OpenFlags`
- src/inner_connection.rs — core connection implementation (open, execute, prepare, transaction)
- src/statement.rs — prepared statements, `query_map`, `query_and_then`
- src/row.rs — row accessor (`row.get`, `row.get_ref`)
- src/column.rs — column metadata
- src/params.rs — parameter binding (`params!`)
- src/error.rs — `Error` type (SqliteError, variants: InvalidColumnName, QueryReturnedNoRows, etc.)
- src/backup.rs — online backup support
- src/transaction.rs — `Transaction` guard (commit/rollback atomicity)
- src/types.rs — `ToSql`, `FromSql` traits for Rust<->SQLite conversion
- src/busy.rs — busy handler / timeout
- src/cache.rs — statement cache
- libsqlite3-sys/ — bundled SQLite C sources (build-time, via `bundled` feature)

Tests:
- tests/auto_ext.rs
- tests/config_log.rs
- tests/deny_single_threaded_sqlite_config.rs
- tests/hook_no_mem.rs
- tests/vtab.rs
- [[test]] targets in Cargo.toml: auto_ext, config_log, deny_single_threaded_sqlite_config, vtab

## License
MIT (LICENSE at repo root; Cargo.toml `license = "MIT"`)

## Dependency list
Direct (Cargo.toml [dependencies]):
- libsqlite3-sys = 0.41.0 (path: libsqlite3-sys) — SQLite C library bindings; `bundled` feature compiles SQLite from source
- rusqlite-macros = 0.4.4 (path: rusqlite-macros) — optional procedural macros
- bitflags = 2.6.0
- fallible-iterator = 0.3
- fallible-streaming-iterator = 0.1
- smallvec = 1.6.1
- Optional (feature-gated): jiff 1.0, time 0.3.52, chrono 0.4.42, serde_json 1.0.45, csv 1.1, url 2.1, uuid 1.28, hashlink 0.12

Transitive (not de-inspected individually; recorded at declaration level): libsqlite3-sys pulls in cc and pkg-config for builds only when not bundled.

Dev-dependencies: doc-comment 0.3, tempfile 3.1.0, regex 1.5.5, uuid 1.28, unicase 2.6.0, self_cell 1.1.0, bencher 0.1

## Compatibility assessment
- Platform: Windows native supported (AppVeyor CI present; `bundled-windows` feature; `bundled` compiles SQLite from source, no system sqlite3 required)
- Language: Rust (edition 2024, rust-version 1.89.0). Fits the Rust integration layer requirement.
- Runtime: in-process embedded SQLite (no server, no network, no credentials). Offline/credential-free operation fully supported.
- Clean-room / external-capability-first: rusqlite is independently maintained (rusqlite developers), not kaldrax.git. Interface is raw SQL + Rust bindings, not copied from kaldrax. MIT license permits reuse.
- Durability: `Transaction` guard provides commit/rollback atomicity; `backup.rs` supports online backup. fsync-equivalent durability must be verified at integration (pragma `synchronous`/`journal_mode`).
- Restart persistence: file-backed SQLite database persists across restarts by default.

Gap: no built-in project-scoped record model, agent_id scoping, approval workflow, expiry, or SHA-hash verification — these are Kaldrax-layer concerns to be built as adapters around rusqlite, not supplied by rusqlite.

## Interface description (exposed APIs)
- `Connection::open(path) -> Result<Connection>` — open/create SQLite database file
- `Connection::open_in_memory() -> Result<Connection>` — in-memory database
- `conn.execute(sql, params) -> Result<u64>` — execute statement, returns rows affected
- `conn.prepare(sql) -> Result<Statement>` — prepare a statement
- `stmt.query_map(params, closure) -> Result<Rows>` — map rows to Rust types
- `stmt.query_and_then(params, closure) -> Result<Rows>` — fallible row mapping
- `Transaction::new(conn) -> Transaction`; `tx.commit()` / `tx.rollback()` — atomic write unit
- `conn.execute_batch(sql) -> Result<()>` — execute multiple statements
- `Error` type with variants: InvalidColumnName, QueryReturnedNoRows, SqliteFailure, etc.

Note: rusqlite is a low-level SQL binding. The Kaldrax `memory.store/retrieve/query/approve/expire/list_shared` interface must be implemented as a schema + adapter layer on top of these primitives (tables keyed by project_id, agent_id, scope, expiry, approved flag, record hash).

## Test evidence (existing tests in candidate)
- tests/vtab.rs — virtual table test
- tests/hook_no_mem.rs — hook test
- tests/config_log.rs — config/log test
- tests/auto_ext.rs — auto-extension test
- Cargo.toml [[test]] targets: auto_ext, config_log, deny_single_threaded_sqlite_config, vtab
- tests are run via `cargo test`; build via `cargo build` (not executed during discovery)

No acceptance-level tests for the Kaldrax-specific memory interface exist in rusqlite (expected: that interface is Kaldrax-authored glue).

## Selection rationale
- Requirement: SQLite persistence, project-scoped records, agent-private/shared memory, retrieval+ranking, expiration, restart persistence.
- rusqlite is the standard, actively-maintained Rust SQLite binding (docs.rs, crates.io, Firefox/ production usage), with `bundled` feature that compiles SQLite from source — no system dependency, works offline on Windows.
- MIT license (permissive, compatible with clean-room reuse).
- Provides the durability primitives (transactions, backup) the Kaldrax memory layer needs; scoping/approval/expiry/hash are added by Kaldrax adapters.
- No network, no credentials, no server — matches offline/credential-free runtime requirement.

## Compliance with clean-room / external-capability-first constraints
- Independent upstream: yes (rusqlite developers), not kaldrax.git.
- No source copied from kaldrax.git: confirmed (rusqlite predates and is unrelated).
- Interface not copied from kaldrax: rusqlite exposes raw SQL/Rust bindings; Kaldrax `memory.*` interface is Kaldrax-authored.
- License recorded: MIT.
- No build scripts executed: confirmed (read-only clone + file inspection only).
- Builds in isolated/network-disabled runner: `bundled` feature compiles SQLite from source without network.

## Verdict: SUITABLE (with Kaldrax adapter layer)
