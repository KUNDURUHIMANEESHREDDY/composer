# Adapter selection P0

Select a candidate route for one capability edge with the integration crate's
select_adapter API. The caller provides a reviewed set of route candidates for
the same source/target languages and the evidence required by that route.
Ranking is deterministic: native Rust import (opt-in), isolated JSON process,
bounded C++/Python FFI. WebAssembly and API integration are explicitly blocked
until a verified execution runner exists. API code generation is not API runtime
acceptance. Missing evidence prevents selection; no unsafe fallback.

Selection is advisory: it does not verify a source hash, perform license review,
authorize execution, synthesize a contract, or attest that integration passed.
The caller must use the existing route-specific verifier and independent tests.
The process bridge assumes an already reviewed JSON interface; arbitrary
language pairs are not automatically converted. The FFI candidate assumes
a reviewed supported ABI inside the existing isolated harness.

Run:
    cargo run --offline --locked -p composer-cli --bin composer-select-adapter -- --spec examples/adapter-selection.json
    cargo test --offline --locked -p composer-integration --lib adapter_selection::tests

The example evidence is illustrative, not actual source review. CLI reports
a recommended or blocked plan; both explicitly report no authorization and
no integration verification. Full integration and live multi-repository
acceptance remain separate gates.

## Artifact-backed process selection

Use CLI mode observe_process with capsule, contracts (JSON array of
PolyglotContractCase), review (ProcessAdapterReview), and optional policy.
The observer hashes and checks the actual capsule, exact contract bytes,
entrypoint membership and the review's pinned revision, then inspects the
local immutable Docker image without running it. A stale review, tampering,
missing runtime, mutable tag or inconsistent contract blocks the route.
The review is still supplied by a reviewer; the observer does not attest
upstream authenticity or independently establish semantic/legal approval.
Policy-only mode remains explicitly unchecked and non-executing.
Other adapter routes still require route-specific artifact collectors.
