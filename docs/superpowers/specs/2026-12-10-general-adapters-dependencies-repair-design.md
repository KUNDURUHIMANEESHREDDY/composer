# General adapters, dependency closure, typed repair — design

Approved scope: all three, in order, one bounded slice each. No new
dependencies, no benchmark hardcoding, no execution-authority changes.
Existing fail-closed gates and independent acceptance stay unchanged.

## 1. General JSON adapters (`crates/integration/src/json_adapter.rs`)

Today: flat bijective scalar renaming only. Extend the generated Python
adapter (data unchanged in shape: `JsonAdapterField {source,target,kind}`):

- Dotted paths (`user.name` -> `customer.full_name`), depth 1–4, each
  segment a safe identifier (existing `field_name` rules).
- Trailing `[]` on the last segment = bounded list (≤256) of that scalar.
- Reject duplicate leaf paths and leaf/intermediate prefix collisions on
  each side.
- Generated adapter validates the exact input tree (no extra/missing keys,
  intermediate nodes are objects) and builds the exact nested output tree.
- Flat fields keep identical semantics; existing callers are untouched.

Alternatives rejected: new struct field (breaks every literal), new
`ApiScalar` variants (breaks exhaustive matches workspace-wide).

## 2. Dependency closure (`crates/integration/src/dependencies.rs`)

Native resolvers (Cargo/npm/…) already solve versions; do not duplicate a
solver. Add a pure analyzer for an already-resolved `Cargo.lock`:

- Parse bounded (≤1 MiB) lockfile text; list packages, workspace roots
  (source-less `[[package]]` entries), their direct dependencies, the full
  transitive closure, unreachable packages, duplicate-name version sets,
  and dependency references with no matching package.
- Report only — it never selects versions and never authorizes code.

## 3. Typed repair classification (`crates/orchestration/src/construction_repair.rs`)

Today: `classify()` returns `&'static str` matched from error substrings.
Introduce `RepairFailureClass` enum with the same string values for
JSON/history compatibility:

- `as_str()`, `is_repairable()` (all classified classes), `from_error(&str)`.
- Non-repairable signals (integrity/license/destination/bounds/invalid
  independent contracts) still take precedence and yield `None`.
- `State.reason` becomes the enum; behavior of `run_repair*` is unchanged.

## Verification

Per slice: targeted `cargo test` (offline, locked), executed generated
Python adapter for slice 1, `cargo fmt --check` on touched files via
`cargo fmt --all -- --check`, workspace build. Honest limits retained in
`docs/architecture` notes where behavior changed.
