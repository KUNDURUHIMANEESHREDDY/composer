# Approval Decision Record — persistent-memory

Capability id: persistent-memory
Capability name: Persistent Memory (SQLite persistence)
Plan id: kaldrax-composed-build
Task id: t5
Wave: 4
Discovery report: docs/plan/kaldrax-composed-build/wave3-discovery/01-persistent-memory.md
Decision model: model advisory only; explicit owner authorization required

## Decision

APPROVED-pending-owner (decision_pending_owner)

Owner authorization is REQUIRED before acquisition. This record is advisory; no acquisition or integration may proceed without an explicit owner decision recorded in the owner-attestation schema below.

## Grounds

Interface fit: Satisfied. rusqlite exposes `Connection::open`, `execute`, `prepare`, `query_map`, `query_and_then`, `Transaction` (commit/rollback atomicity), `backup`, and the `Error` type. These primitives satisfy the Kaldrax `memory.store/retrieve/query/approve/expire/list_shared` interface via a Kaldrax-authored adapter layer (schema keyed by project_id/agent_id/scope/expiry/approved/record-hash is Kaldrax-layer, not supplied by rusqlite). rusqlite is a low-level SQL binding; the Kaldrax memory interface is Kaldrax-authored glue, not copied from rusqlite.

License compatibility: Satisfied. MIT license (LICENSE at repo root; Cargo.toml `license = "MIT"`). Permissive, OSI-approved, compatible with clean-room reuse. No restrictive or non-OSI license detected.

Dependency closure: Satisfied at declaration level. Direct deps: libsqlite3-sys 0.41.0 (path: libsqlite3-sys), rusqlite-macros 0.4.4 (optional), bitflags 2.6.0, fallible-iterator 0.3, fallible-streaming-iterator 0.1, smallvec 1.6.1. Optional feature-gated: jiff, time, chrono, serde_json, csv, url, uuid, hashlink. Transitive: libsqlite3-sys pulls cc/pkg-config for builds only when not bundled. `bundled` feature compiles SQLite from C source — no system sqlite3 required, works offline on Windows. All are standard Rust crates; no unacceptable infrastructure detected. Dev-deps not part of runtime closure.

Isolation requirements: Satisfied. In-process embedded SQLite; no server, no network, no credentials. Offline/credential-free operation fully supported. `bundled-windows` feature supports Windows native. No build scripts executed during discovery (read-only clone + file inspection only). Builds in isolated/network-disabled runner via `bundled` feature.

Security implications: Low risk. No network, no credentials, no server. Durability/fsync (pragma `synchronous`/`journal_mode`) and transaction atomicity must be verified at integration. No secrets in scope.

Clean-room / external-capability-first: Satisfied. rusqlite is independently maintained (rusqlite developers), not kaldrax.git. No source or interface copied from kaldrax.git.

## Owner-attestation schema (fields referenced)

- scope: owner-authorized-development
- decision: authorize-isolated-development (pending explicit owner authorization)
- owner: pending-owner-authorization
- date: 2026-12-20
- reviews_sha256: pending-owner-supplied (no reviews JSON supplied by model; owner must provide exact reviewed source/closure evidence and compute digest via Get-FileHash -Algorithm SHA256)
- evidence: bounded text — model advisory review of wave3-discovery/01-persistent-memory.md; read-only source inspection; license MIT; dependency closure at declaration level; no build scripts executed; integration-level durability verification outstanding
- cache_sha256: pending-owner-supplied (owner must supply reviewed cache root and compute via cache_digest)

## Blocked-capability remediation path

Not applicable — capability is not blocked. If the owner elects to BLOCK persistent-memory, no kaldrax.git fallback is permitted as a capability source (clean-room constraint); the owner must either approve an alternative external SQLite binding or document a Kaldrax-authored in-process storage replacement. Remediation path: re-run discovery for an alternative external capability, then re-enter the approval gate.

## Record status

decision_pending_owner — awaiting explicit owner authorization before acquisition.
