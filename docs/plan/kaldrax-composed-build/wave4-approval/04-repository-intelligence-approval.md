# Approval Decision Record — repository-intelligence

Capability id: repository-intelligence
Capability name: Repository Intelligence (Multi-language Parsing & Dependency Graph)
Plan id: kaldrax-composed-build
Task id: t5
Wave: 4
Discovery report: docs/plan/kaldrax-composed-build/wave3-discovery/04-repository-intelligence.md
Decision model: model advisory only; explicit owner authorization required

## Decision

APPROVED-pending-owner (decision_pending_owner)

Owner authorization is REQUIRED before acquisition. This record is advisory; no acquisition or integration may proceed without an explicit owner decision recorded in the owner-attestation schema below.

## Grounds

Interface fit: Satisfied. tree-sitter exposes the C API (`ts_parser_new`, `ts_parser_set_language`, `ts_parser_parse`, `ts_tree_root_node`, `ts_node_child`, `ts_node_type`, `ts_node_start_byte`/`ts_node_end_byte`, `ts_query_new`/`ts_query_exec`, `ts_language_version`) and Rust bindings (`Parser`, `Tree`, `Node`, `TreeCursor`, `Query`, `Language`). These satisfy the Kaldrax `intelligence.inventory/graph/impact/select_tests` interface via Kaldrax adapters: inventory -> walk files + parse each with tree-sitter; graph -> build nodes/edges from CST symbol references; impact -> traverse graph from change_set; select_tests -> heuristic matching (Kaldrax-layer). Graph v2 schema, deterministic symbol IDs, import resolution, and the 50k-file/1MB limits are Kaldrax-layer concerns. Language grammars for Rust/Python/JS/TS/TSX/Go are separate external repositories acquired at runtime — not part of tree-sitter itself.

License compatibility: Satisfied. MIT License (LICENSE at repo root; Cargo.toml `license = "MIT"`). Permissive, OSI-approved. No restrictive or non-OSI license detected.

Dependency closure: Satisfied at declaration level. Workspace deps include anstyle, anyhow, bstr, cc, clap, ctor, dialoguer, dunce, etcetera, glob, hashbrown, heck, indexmap, libloading, log, memchr, once_cell, regex, serde, serde_json, tempfile, thiserror, tiny_http, topological-sort, walkdir, and tree-sitter 0.28.0 (path: ./lib, C core compiled via cc crate). Build tools: cc, pkg-config. Language grammars (tree-sitter-rust, tree-sitter-python, etc.) are separate acquisitions — dependency closure for those is a separate review. All workspace deps are standard Rust crates; no unacceptable infrastructure detected.

Isolation requirements: Satisfied. In-process parsing library; read-only analysis (parsing does not execute repo code); no network, no credentials. Offline operation fully supported. C core compiled via cc crate (offline); Rust crates via cargo offline. Windows native supported (dunce for Windows paths; CI cross-platform). No build scripts executed during discovery.

Security implications: Low risk. Read-only parsing; no code execution. Language grammars loaded at runtime from external repositories — grammar source integrity and license must be reviewed separately at acquisition time.

Clean-room / external-capability-first: Satisfied. tree-sitter is independently maintained (Max Brunsfeld et al.), not kaldrax.git. No source or interface copied from kaldrax.git.

## Owner-attestation schema (fields referenced)

- scope: owner-authorized-development
- decision: authorize-isolated-development (pending explicit owner authorization)
- owner: pending-owner-authorization
- date: 2026-12-20
- reviews_sha256: pending-owner-supplied (no reviews JSON supplied by model; owner must provide exact reviewed source/closure evidence and compute digest via Get-FileHash -Algorithm SHA256)
- evidence: bounded text — model advisory review of wave3-discovery/04-repository-intelligence.md; read-only source inspection; license MIT; dependency closure at declaration level; language grammars noted as separate acquisitions; no build scripts executed
- cache_sha256: pending-owner-supplied (owner must supply reviewed cache root and compute via cache_digest)

## Blocked-capability remediation path

Not applicable — capability is not blocked. If the owner elects to BLOCK repository-intelligence, no kaldrax.git fallback is permitted as a capability source (clean-room constraint); the owner must either approve an alternative external parsing library or document a Kaldrax-authored CST parser. Remediation path: re-run discovery for an alternative external capability, then re-enter the approval gate. Language grammar acquisitions remain a separate review gate.

## Record status

decision_pending_owner — awaiting explicit owner authorization before acquisition.
