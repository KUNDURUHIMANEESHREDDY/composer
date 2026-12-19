# Software Composer Audit — Baseline Contract (t1)

## Repo identity
- Path: C:\Users\himan\Downloads\composer-main\composer-main
- Project: Software Composer (Rust workspace), edition 2024, rust-version 1.90, version 0.1.0
- Surface: 6 workspace crates (core, repository, intelligence, integration, orchestration) + 2 apps (cli, api), ~202 .rs files
- Git: none (not a git checkout); target/: absent (never built here); Cargo.lock: present
- Toolchain: cargo/rustc 1.100.1

## Scope (t2–t4)
In scope: all six workspace crates, both app entry points, Cargo.toml/Cargo.lock, README/AGENTS.md/docs, AGENTS.md P0 gates.
Out of scope: external network fetches, upstream crate source beyond Cargo.lock identities, production release certification.

## AGENTS.md P0 acceptance gates
1. cargo test --workspace --locked --offline
2. cargo fmt --all -- --check
3. cargo clippy --workspace --all-targets -- -D warnings
4. cargo test -p composer-orchestration --lib autonomous_sources --locked --offline
5. cargo test -p composer-orchestration --lib registry_polyglot --locked --offline
6. cargo test -p composer-orchestration --lib unified_construction --locked --offline

## P0 three-app gate (from tests/run_cross_registry_remaining.py)
- number-to-words
- Roman parity
- HTML entity processing
Each: independently specified and verified behavior; development acceptance (not release certification).

## Known blockers
- Build toolchain missing: MSVC linker link.exe not found; cargo check/cargo test fail at zmij/tree-sitter-language build scripts before any Rust code compiles. Fix: install MSVC C++ Build Tools or rustup target add x86_64-pc-windows-gnu + -C linker=gcc (needs network).
- This blocks t4 (cargo fmt/clippy/test gates) — cannot run until toolchain is available.

## Static findings already observed (input to t2)
- ~13 todo!, 6 unimplemented!, 57 panic! across workspace (README lists these as under development: adapter generation, complex solving, hostile-code hardening, autonomous repair).
- crates/intelligence/boundary.rs: 750 lines, 10 unit tests; conservative import closure with dedup (handled_files), BTreeSet ordering, Python __init__.py transitive inclusion. Two risk areas flagged: import-target fallback (:180-184) and single-unknown-target downgrade to UnresolvedOrExternal (:185-196) — conservative by design.
- crates/intelligence Cargo.toml lists all workspace deps (tree-sitter grammars, serde, etc.).
- 3 standing warnings on static-analysis limits in boundary.rs.

## Deliverable for t1
This baseline contract document. Acceptance: scope enumerated, P0 gates listed, blockers recorded, pre-existing static findings catalogued for t2 to act on.

## Next steps
- t2: static audit all seven crates (static review of patterns, TODOs, panics, safety)
- t3: README/AGENTS.md/docs consistency with code
- t4: run cargo fmt/clippy/test gates (blocked pending toolchain fix)
- t5: compile findings + change recommendations

## Evidence
- crates/intelligence/boundary.rs read in full (750 lines, tests at end)
- Workspace Cargo.toml dependency declarations read
- AGENTS.md read in full
- crates/* Cargo.toml manifests read

