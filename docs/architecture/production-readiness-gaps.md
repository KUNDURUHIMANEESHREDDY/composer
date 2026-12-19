# Production-readiness gaps (2026-12-19)

Acceptance-focused triage of what Composer still lacks before a production release. Evidence is from current tree (reads only, no behavior claims beyond code/docs); each item has a current state, close-out criteria, and the smallest next slice. Items marked **research-sized** are spikes/questions, not PR plans — the gate does not require them.

Evidence base: `README.md` "Current limitations", `AGENTS.md` "Known boundaries" and P0 scope, `docs/architecture/verification-hardening.md`, `docs/architecture/threat-model.md`, `docs/architecture/owner-authorized-development.md`, `crates/orchestration/src/assisted.rs`, `crates/integration/src/manifest_runtime.rs`, `.github/workflows/rustsec-audit.yml`, `upstream-dependency-security.yml`.

## 1. Private-repository credential broker

**Current state:** Acquisition hard-blocks anything but public HTTPS GitHub: `crates/repository/src/lib.rs:595` sets `GIT_ASKPASS=""` and `GIT_ALLOW_PROTOCOL=https`; same in `crates/integration/src/upstream_git.rs:469`. No broker, token handling, or credential-passing exists. Private repos / git dependencies / unpublished registries are out of scope.

**Close-out criteria:** An operator can point Composer at a private GitHub/GitLab repo (or private crate registry) with an operator-supplied credential (token/SSH key), acquire shallow, verify archive integrity + license + OSV exactly as public path, and never write the credential into logs or capsule metadata.

**Smallest next slice (PR-sized):** None that stays within current security model — moving to private repos changes the trust boundary (credential at rest, rotation, secret scanning). Mark as research-sized: design question first ("where do credentials live: env, OS keychain, Vault?"), then a thin `CredentialBroker` trait with a `git_askpass` shim wired into `repository/src/lib.rs` clone invocation.

**Dependency:** credential lifecycle (rotation/revocation) outside Composer scope.

## 2. License/SPDX legal compatibility determination

**Current state:** `crates/integration/src/dependencies.rs:48-49`: "SPDX expressions are syntax-checked only"; test name `parses_spdx_boolean_expressions_without_claiming_identifier_validation` (:687). License evidence is copied verbatim into `capsule/licenses/` but not interpreted, compared against policy, or cleared. `compatibility.rs:443` echoes the same.

**Close-out criteria:** Given an operator license policy (allowed SPDX set, copyleft ban, notice requirement), Composer rejects a capsule whose dependency closures contain unallowed identifiers, and emits per-file notice obligations for integration outputs.

**Smallest next slice (PR-sized):** A read-only `LicensePolicy` struct loaded from an operator file, checked against capsule `licenses/` + manifest SPDX strings at capsule-verify time, output as `license_review_result` JSON (advisory, not legal clearance). Do not interpret upstream files beyond declared identifiers — manual review remains mandatory.

**Research-sized beyond:** correlating declared identifiers with actual file headers/NOTICE files.

## 3. Capsule producer signatures / authenticity attestation

**Current state:** `crates/integration/src/verify.rs:24-26`: "The capsule format does not provide a producer signature or authenticity attestation"; `verify.rs:178` `authenticity_attested:false`, asserted in test :287. Capsule SHA-256s give internal consistency only.

**Close-out criteria:** Every published capsule carries an operator-issued attestation over its `manifest.json` digest (source Git blob IDs + hashes), verifiable offline against a pinned key before construction.

**Smallest next slice (PR-sized):** Add `provenance_signature` field to capsule manifest (operator-produced, e.g. Ed25519 over canonical JSON), verified at `verify-capsule` + `verify-rust` time when `--provenance-key` supplied; absent key = warning, not hard failure (preserves current workflow).

**Research-sized beyond:** key distribution, rotation, transitive attestation of dependencies.

## 4. VM-grade isolation for untrusted execution

**Current state:** `verify-rust` runs Docker (`--network=none --read-only --cap-drop=ALL --security-opt=no-new-privileges --user 65534 --memory/cpu/pids limits`, 240s) — `crates/integration/src/verified.rs:1950-1955`. gVisor `runsc` opt-in refuses fallback (`:1497-1507`). README:127 explicitly: "Docker is not production-grade hostile-code isolation."

**Close-out criteria:** Untrusted third-party source/build scripts execute only inside a hardware-isolated microVM with memory/CPU/network limits, no host filesystem access beyond read-only scratch, and recorded image content IDs.

**Smallest next slice (PR-sized):** None meaningful without infra — the Docker→microVM step is ops/environment work (Firecracker/gVisor runner selection, host policy), not Composer code. Document the upgrade path: replace `docker run` invocation with `runsc`/`firecracker` equivalent behind an env-selected runtime, keep evidence shape identical.

**Dependency:** hardened runner provisioning is outside the repo.

## 5. General-purpose adapter generation

**Current state:** Adapter contracts are draft artifacts (`crates/integration/src/compatibility.rs:658` `draft_requires_review`), reviewed manually. Bounded engines exist (polyglot graph, semantic polyglot, structured ABI, multifile Rust 2–32 files), but no general cross-language or arbitrary source patching.

**Close-out criteria:** None realistic to automate fully — adapter correctness is semantic (type/behavior mapping), and Composer treats generation as advisory only.

**Smallest next slice (PR-sized):** Expand the existing draft contract to carry "unresolved mapping questions" as structured JSON fields with confidence scores, surfaced by `composer compatibility` and required-to-sign-off before `integrate`. No auto-patch.

**Research-sized beyond:** synthesizing compilable adapters from two ASTs.

## 6. General dependency solving beyond reviewed caches

**Current state:** Native resolvers cover Cargo/Python/npm/Go/C++ (`crates/integration/src/native_resolution.rs`, `polyglot_dependencies.rs`) but against operator-admitted reviewed caches with archive-digest/integrity binding (`registry_provenance.rs:56-60`, npm sha512 `staged_acquisition.rs:237`). `verify-rust` does offline transitive Cargo resolution for standalone targets with pre-cached crates only. General package solving, arbitrary version ranges, transitive resolution beyond reviewed closure — not implemented. Vuln scanning (cargo-audit, OSV, CodeQL) runs in CI, not product runtime.

**Close-out criteria:** Resolver admits a dependency only from an operator-reviewed cache entry with verified integrity; rejects anything not pre-reviewed; CI gates on OSV/cargo-audit/CodeQL findings.

**Smallest next slice (PR-sized):** none — scope is intentionally bounded; document that adding registries requires reviewed-cache ingestion first (existing `scripts/build_reviewed_caches.py` pattern generalized per ecosystem).

## 7. Independent human source/security certification for production release

**Current state:** Owner-authorized development trials (single-use attestations, reviewed caches, independent contract tests) are explicitly **not** independent certification: `AGENTS.md:13-14`, `docs/architecture/owner-authorized-development.md`. `RUN_CONSTRUCT_MODE.md` trial records `independent_release_certified:false`.

**Close-out criteria:** A human source/security reviewer (not the model operator) signs each application's source, license, and behavior evidence; release artifacts carry that signature; the model's own "passed" verdicts are inadmissible as certification.

**Smallest next slice (PR-sized):** The `development-authorization.json` written at publication (`tests/run_cross_registry_remaining.py:204-208`) already carries scope/owner/date/hash/certified:false. Extend with a `human_certification` optional block (reviewer identity, date, evidence refs) gated by an explicit `--certify-reviewer` flag — records intent, Composer does not validate the reviewer.

**Dependency:** the human reviewer and their process are outside Composer.

## 8. Unified native CLI completion

**Current state:** 36 standalone bins in `apps/cli/src/bin/` plus `main.rs` (42 subcommands). Main CLI now has `discovered-graph` subcommand (commit d6a24d2, mirrors packet-pinned bin); remaining bins are sole entry points for their functions. No packet re-pin needed yet.

**Close-out criteria:** One `composer` command tree covers validate-spec → inspect → analyze → recommend → capsule → verify-capsule → compatibility → integrate → verify-rust → discovered-graph construct; every bin either main subcommand or exec-shim with unchanged name/argv; P0 trio (`validate-spec`, `discovered-graph construct`, `verify-rust`) reachable via main CLI.

**Smallest next slice (PR-sized):** Agent-inventoried plan (subagent output pending at time of writing): shim `composer-infer-architecture`/`composer-construct-unified` duplicates, absorb 5 zero-reference bins (`construct-upstream`, `infer-interfaces`, `inferred-polyglot-graph`, `inferred-structured-graph`, `structured-abi`) as main subcommands, leave schema-differing bins unchanged. Bin names preserved throughout — workflows/packaging unaffected until re-pin.

## Items not counted against P0

Items 1–7 are production-release concerns, explicitly outside the P0 three-app gate (`AGENTS.md:11-13` freezes feature expansion until number-to-words, roman-parity, entity-escape deliver verified behavior). The P0 gate itself is missing 2 of 3 successful trials per app (round 2 in progress at time of writing).
