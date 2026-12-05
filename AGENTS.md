# Composer agent instructions

## Architecture and workflow
- Rust workspace: core owns invariants, repository acquires immutable source, intelligence analyzes source using Tree-sitter, integration verifies capsules/dependencies, orchestration coordinates construction; apps/cli and apps/api are entry points.
- Read architecture docs and relevant source/tests before changes. Preserve dirty files and unrelated work; inspect nested AGENTS.md before editing.
- Prefer maintained upstream implementations and reuse existing adapters. Record design tradeoffs, known failures and evidence in docs/architecture or docs/validation. No benchmark-specific hardcoding or simulated success.
- Public metadata/model suggestions are advisory. Never treat them as license review or execution authorization. Pin source identities, check archive integrity, enforce reviewed caches/images, protect credentials, and do not run untrusted upstream build scripts on the host.
- Independent acceptance contracts remain outside model prompts. Verify exact outputs, failure handling and atomic publication; do not weaken security or acceptance for convenience.

## Commands and gates
- cargo test --workspace --locked --offline
- cargo fmt --all -- --check
- cargo test -p composer-orchestration --lib autonomous_sources --locked --offline
- cargo test -p composer-orchestration --lib registry_polyglot --locked --offline
- cargo test -p composer-orchestration --lib unified_construction --locked --offline
- Run relevant Python and opt-in live Docker/model fixtures documented in docs/architecture. Distinguish ignored, mocked, live, failed and unavailable tests.
- Before releases verify build, dependency/security CI, independent acceptance, reproducible packaging, performance and rollback. Review versioning/changelog and measure accuracy/latency/resources against prior baselines when relevant; report actual results and blockers.
- Optimize resource/API cost and usability/accessibility. Make reversible engineering decisions independently; seek authorization for destructive, costly or irreversible changes.

## Known boundaries
- Unified native CLI still requires reviewed stages/catalog. The discovered Python/JavaScript graph route binds an inferred architecture before discovery, provisions reviewed manifest dependencies when enabled, and uses one native publication transaction. Exact source approvals and independent interface/behavior contracts remain mandatory.
- Native resolvers and CI scans already exist; do not duplicate them. A passing compilation or metadata query is not a verified constructed application.
