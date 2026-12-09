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

## Artifact-backed bounded C++/Python FFI selection

The observe_ffi mode binds the review's exact capsule and contract hashes
to an OwnedNativeAbiSpec, ordered list of one to eight flat .cpp units,
and SHA256 of that spec, units, and generated ABI draft. A review supplies
source_review (the same fields as ProcessAdapterReview, with entrypoint set
to the reviewed header, source=cpp, target=python), signature,
translation_units, and abi_sha256. Use fingerprint_ffi with signature and
translation_units to obtain the digest before independent review.

The observer checks header/unit membership, generated path collisions,
contract JSON shape and arity, and an immutable local image ID.
It does not compile the ABI or establish that the image contains g++ and
Python. The actual isolated native ABI verifier must still run before any
integration claim. Runtime capability, dependency, license and contract
review assertions remain explicit. The fingerprint is not a signature.
Other routes and upstream Git object comparison remain separate tasks.

## Discovery integration: advisory boundary assessment

Public Python/JavaScript process discovery now evaluates all five route
kinds against the Rust JSON orchestration boundary. The report includes
adapter_assessment alongside pinned-candidate protocol hints. Exact source
license approval only supplies the license assertion; the remaining
evidence is deliberately unavailable at metadata inspection time.
No route is selected solely from discovery metadata. This performs no
additional source acquisition, runtime probing or execution.

After an existing approved process component passes independent preflight,
the construction report records the actual process_bridge route and
the count of verified cases under adapter_evidence, alongside the
original advisory assessment. This records the existing execution path;
it does not claim the new selector authorized execution, prove independent
upstream authenticity or enable native/FFI/WASM/API dispatch. Existing
approval matching, preflight gates and packet inputs are unchanged.
