# Software Composer Audit — Final Report (t5)

## Summary
The Software Composer Rust workspace is structurally sound but cannot be built or tested in this environment. All AGENTS.md P0 gates (cargo test/fmt/clippy) are blocked by a missing MSVC linker. Nine documentation cross-reference gaps exist between AGENTS.md/README.md and the actual file layout. Static review found 73 todo!/unimplemented!/panic! markers, 74 unsafe references (mostly legitimate Win32 FFI), and heavy unwrap()/expect() usage concentrated in test code. No code changes are required for the findings themselves; the primary blocker is environmental (toolchain).

## Repo identity
- Path: C:\Users\himan\Downloads\composer-main\composer-main
- Project: Software Composer (Rust workspace), edition 2024, rust-version 1.90, version 0.1.0
- Surface: 6 workspace crates (core, repository, intelligence, integration, orchestration) + 2 apps (cli, api), ~202 .rs files
- Git: none (not a git checkout); target/: absent (never built here); Cargo.lock: present
- Toolchain: cargo/rustc 1.100.1

## Blocker: MSVC linker missing (blocks all P0 gates)
cargo check --workspace --locked --offline exits 101:
  error: linker `link.exe` not found
  note: the msvc targets depend on the msvc linker but `link.exe` was not found
  note: please ensure that Visual Studio 2017 or later, or Build Tools for Visual Studio were installed with the Visual C++ option
Failing build scripts: tree-sitter-language, quote, zmij, serde, thiserror, proc-macro2, icu_properties_data, icu_normalizer_data, generic-array.
No Rust code compiles. cargo fmt, cargo clippy, cargo test all blocked.
Unblock: install MSVC C++ Build Tools (Visual C++ option) or `rustup target add x86_64-pc-windows-gnu` with a GNU linker. Both require network access.

## Static audit findings (t2)
### todo! / unimplemented! / panic!: 73 matches
Production-code panics (not test fixtures):
- crates/repository/src/lib.rs:1083 (nonretryable failure), :1097 (cleanup failure cannot retry), :1327 (no explicit environment policy)
- crates/orchestration/src/scheduler.rs:4382 (wrong engine)
- crates/orchestration/src/portable_scheduler.rs:484, :716
- crates/orchestration/src/portable_durable_ledger.rs:241, :538, :553, :565
- crates/orchestration/src/assisted.rs:2642, :2768, :2844, :2882, :2911 (unknown/unexpected operation)
- crates/core/src/capability_wire.rs:349, :352, :355, :358 (root/list/record/float match arms)
Remaining matches are test fixtures, assertions, or conservative error paths in crates/integration and crates/orchestration.

### unsafe: 74 matches
Legitimate Win32 FFI unsafe blocks in crates/repository/src/git_process_windows.rs (:50, :73, :78, :87, :103, :112, :132, :153, :164, :166) and crates/orchestration/src/native_construction.rs (:131, :154, :171). Remaining occurrences are error-message strings containing the word "unsafe", not unsafe {} blocks. No apparent memory-safety violations from review, but FFI surface warrants dedicated review.

### unwrap() / expect(): 3368 matches
Heavily concentrated in crates/integration and crates/orchestration test files (expected in tests). Production usage visible in apps/api/src/lib.rs (:103, :106, :135, :138, :141, :142, :165, :168, :182, :185) and apps/cli/src/main.rs (:2118–:2268). No immediate action required; review if hardening is pursued.

### crates/intelligence/boundary.rs risk areas (750 lines, 10 unit tests)
- :180-184 import-target fallback: resolved_files -> resolved_file. Review for correctness.
- :185-196 single-unknown-target downgrade to UnresolvedOrExternal while known targets still included — conservative by design, intentional over-flagging.
- 3 standing warnings on static-analysis limits.

## Docs/code consistency gaps (t3)
Nine references in AGENTS.md/README.md point to missing files or directories:
1. AGENTS.md:12 — tests/run_cross_registry_remaining.py (tests/ dir empty)
2. AGENTS.md:14 — docs/architecture/owner-authorized-development.md (docs/ dir empty)
3. AGENTS.md:15 — docs/validation/candidate-selection-pilot-20261205.md (missing)
4. AGENTS.md:33 — docs/validation/capability-gap-decisions-20261206.md (missing)
5. AGENTS.md:5 — nested AGENTS.md (none exists; only root AGENTS.md)
6. README:27 — docs/architecture (missing)
7. README:28 — docs/adr (missing)
8. README:29 — examples (missing)
9. README:101 — docs/validation/pinned-public-multifile-rust.md (missing)
10. README:249 — docs/architecture/overview.md, repository-intelligence.md, verification-hardening.md; docs/validation/pinned-public-rust-repositories.md; docs/architecture/mvp-plan.md (all missing)
11. README:41 — examples/project-spec.json (missing)
Positive: README workspace table matches actual crate structure. AGENTS.md architecture matches README design principles. Dev checks (cargo fmt/clippy/test) match across both docs. Rust edition 2024 / min 1.90 consistent.

## P0 gate status (t4)
| Gate | Command | Status | Blocker |
|---|---|---|---|
| cargo test --workspace --locked --offline | cargo test --workspace --locked --offline | BLOCKED | MSVC linker link.exe missing |
| cargo fmt --all -- --check | cargo fmt --all -- --check | BLOCKED | MSVC linker link.exe missing |
| cargo clippy --workspace --all-targets -- -D warnings | cargo clippy --workspace --all-targets -- -D warnings | BLOCKED | MSVC linker link.exe missing |
| autonomous_sources | cargo test -p composer-orchestration --lib autonomous_sources --locked --offline | BLOCKED | MSVC linker link.exe missing |
| registry_polyglot | cargo test -p composer-orchestration --lib registry_polyglot --locked --offline | BLOCKED | MSVC linker link.exe missing |
| unified_construction | cargo test -p composer-orchestration --lib unified_construction --locked --offline | BLOCKED | MSVC linker link.exe missing |

## P0 three-app gate
number-to-words, Roman parity, HTML entity processing (via tests/run_cross_registry_remaining.py). Cannot be assessed — test runner file missing AND build toolchain blocked. Both issues must be resolved before this gate can be evaluated.

## Change recommendations
### P0 (must fix before any gate can pass)
R1. Install MSVC C++ Build Tools with Visual C++ option, or add GNU target via rustup target add x86_64-pc-windows-gnu with a compatible linker. Required to unblock all cargo test/fmt/clippy gates.
R2. Create missing docs/ and tests/ directories and author the referenced files, or remove the dangling references from AGENTS.md and README.md. Specifically: docs/architecture/, docs/validation/, docs/adr/, tests/run_cross_registry_remaining.py, examples/.

### P1 (improve code quality)
R3. Review production-code panic! sites in crates/repository/src/lib.rs, crates/orchestration/src/scheduler.rs, portable_scheduler.rs, portable_durable_ledger.rs, assisted.rs — convert to Result propagation where callers can recover.
R4. Review unwrap()/expect() usage in production code paths (apps/api/src/lib.rs, apps/cli/src/main.rs) — replace with proper error handling.

### P2 (documentation hygiene)
R5. Add nested AGENTS.md files in crates/ directories if per-crate guidance is intended, or remove the "inspect nested AGENTS.md" instruction from AGENTS.md:5.
R6. Once docs/ exists, author owner-authorized-development.md, candidate-selection-pilot-20261205.md, capability-gap-decisions-20261206.md as referenced by AGENTS.md.

## What was NOT done
- No code was modified. All findings are read-only observations.
- No build, test, fmt, or clippy gate could be executed (blocked by R1).
- No independent application acceptance (number-to-words, Roman parity, HTML entity processing) could be assessed (blocked by R1 + missing test runner).
- No network access was used; no crates were downloaded or built beyond cargo check which failed at linking.

## Evidence retained
- docs/audit/baseline-contract.md (t1 deliverable)
- cargo check stderr/stdout captured in t4 output (linker error, exit 101)
- grep results for todo!/unimplemented!/panic!/unsafe/unwrap/expect across all .rs files
- AGENTS.md and README.md full reads with line-numbered gap references

## Next steps
1. Resolve R1 (install MSVC C++ Build Tools or GNU target).
2. Re-run all six P0 gates after toolchain fix.
3. Resolve R2 (create missing docs/tests/examples or remove references).
4. Address R3-R6 as capacity permits.
5. Re-evaluate P0 three-app gate once build passes and tests/run_cross_registry_remaining.py exists.
