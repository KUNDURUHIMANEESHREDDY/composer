# Panic-site triage (2026-12-19)

Supervises the raw grep count cited in docs/audit/audit-report.md ("73 matches"; re-measured 2026-12-19 as 14 todo! / 7 unimplemented! / 57 panic!, including string literals and test fixtures). All 17 previously-cited production-code panic line references were re-read against current tree; **every one is inside test code**, not a production path. None reach untrusted input (repo source, model output, or JSON).

## Sites per file

| File | Line(s) | Context | Class |
|---|---|---|---|
| `crates/core/src/capability_wire.rs` | 349, 352, 355, 358 | `match ... else { panic!() }` arms asserting just-performed encode/decode shape | Test assertion |
| `crates/repository/src/lib.rs` | 1083, 1097 | Closure passed to `recover_pinned_acquisition` asserting exact failure count in test | Test fixture |
| `crates/repository/src/lib.rs` | 1327 | `unwrap_or_else(|| panic!("{name} has no explicit environment policy"))` verifying git env removal | Test assertion |
| `crates/orchestration/src/portable_durable_ledger.rs` | 241 | `Scratch::new` fixture dir creation in test helper | Test harness |
| `crates/orchestration/src/portable_durable_ledger.rs` | 538, 553, 565 | Disposable fixture child-process modes (receipt mismatch, un-terminated fault-injection parent, unknown mode) | Test harness |
| `crates/orchestration/src/portable_scheduler.rs` | 484 | `Scratch::new` fixture dir creation in test helper | Test harness |
| `crates/orchestration/src/portable_scheduler.rs` | 716 | `match ... else { panic!() }` arm in plan-validation test | Test assertion |
| `crates/orchestration/src/scheduler.rs` | 4382 | `match ... else { panic!("wrong engine") }` arm testing `derive_discovery_repairs` output shape | Test assertion |
| `crates/orchestration/src/assisted.rs` | 2642, 2844, 2882, 2911 | Test model mock `_ => panic!("unknown operation")` arm | Test mock |
| `crates/orchestration/src/assisted.rs` | 2768 | Test model mock rejecting unqualified inference | Test mock |

## Verdict

**Do not change.** All are test-only: temporary directories, child-process fault injection, model-mock match arms, and pattern-match arms that assert post-condition invariants already checked by `.unwrap()`/assert_eq! surrounding them. Converting them to `Result` propagation would add noise to test fixtures without changing behavior or hardening anything reachable from input.

**Nothing reachable from untrusted input.** No production-code `panic!` appears at any of the cited lines; remaining `unwrap()`/`expect()` production usage (apps/api/src/lib.rs, apps/cli/src/main.rs) sits outside the grep count because they don't contain `panic!`.

## Not in scope of this doc

- `todo!()`/`unimplemented!()` occurrences (14/7 raw) — mostly test stubs and conservative stub detectors, unchanged here.
- `unwrap()`/`expect()` hardenings — separately tracked; not panic-sites.
- No new `panic!` introduced in any commit since this audit baseline.