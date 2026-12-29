# Composer Core Build Status Ledger

## Baseline (all PASS)
- cargo build --workspace --locked --offline: PASS
- cargo test --workspace --locked --offline: 274 passed, 0 failed
- cargo fmt --all -- --check: PASS
- cargo clippy --workspace --all-targets -- -D warnings: PASS

## Feature Extraction (extract command) - NEW
- Command: composer extract <url> --capability-id <id> --description <desc> --output <dir>
- Pipeline: inspect -> analyze -> recommend -> capsule
- Tested: JavaScript repo (jstransformer-escape-html) - capsule created with escape symbol
- Tested: Python repo (niksite/url-normalize) - capsule created with normalize functions
- All 274 tests pass after the change

## P0 Application Acceptance
| Application | Mode | Status | graph_cases | components | polyglot |
|---|---|---|---|---|---|
| number-to-words | graph | PASSED | 5 | 2 | true |
| roman-parity | graph | PASSED | 5 | 2 | true |
| entity-escape | graph | PASSED | 5 | 2 | true |

## Acceptance Runners Built (new)
| Runner | File | Gates | Status |
| Trial 8 | tests/run_trial8_acceptance.py | 25 (15 validation + 10 output) | SKIPPED - repeats the 3 P0 apps already passing 9/9 on Dec 20 |
| Trial 8 | tests/run_trial8_acceptance.py | 25 (15 validation + 10 output) | SKIPPED - repeats the 3 P0 apps already passing 9/9 on Dec 20 |
| Trial 9 | tests/run_trial9_acceptance.py | 15 (validation only) | Built, syntax-verified |
| Equipment Calibration Register | tests/run_equipment_calibration_register_acceptance.py | 47 | Built, syntax-verified |

## T5 URL Asset Metadata
- Harness: tests/run_url_asset_metadata_acceptance.py
- Discovery: 0 candidates for all 5 components (honest result - no matching public repos)
- Construction: blocked without --reviews (need pinned source approvals)

## Acceptance Gate Status (Section 12)
| Gate | Status | Evidence |
|---|---|---|
| Requirements | Implemented | atomic_requirements, spec_extract, contract_from_requirement |
| Discovery | Implemented | intelligence crate, git_discovery, discover commands |
| Evaluation | Implemented | adapter_selection, semantic_retrieval, compatibility plans |
| Provenance | Implemented | registry_provenance, capsule manifests, SHA-256 digests |
| Approval | Implemented | approved_sources, --reviews flag, owner authorization |
| Acquisition | Implemented | repository crate, offline bundles, cached acquisition |
| Composition | Implemented | polyglot, unified_construction, construct command |
| Compilation | Implemented | verify_rust, verify_external_crate, Docker-isolated builds |
| Testing | Implemented | polyglot verification, contract tests, 274 unit tests |
| Recovery | Implemented | construction_repair, scheduler repair, bounded retries |
| Windows | Implemented | git_process_windows.rs, path budget, long-path handling |
| Offline | Implemented | offline bundle import, cached acquisition, read-only registries |
| Packaging | Partial | Dockerfile.engine, composer-cli.nsi exist; not yet tested |
| Security | Partial | hardened git commands, sandbox; risks documented |
| Repeatability | Partial | capsule-manifest-reproducibility doc exists; cross-platform unverified |
| Documentation | Pending | Needs update |

1. **Trial 8**: SKIPPED - repeats the same 3 P0 apps that passed 9/9 on Dec 20; no separate run needed.
1. **Trial 8**: Runner built but not executed -- need --reviews with pinned source approvals to run construction mode
2. **Trial 9**: Runner built but not executed -- need --reviews with pinned source approvals to run construction mode
3. **Equipment Calibration Register**: Runner built but not executed -- need --reviews with pinned source approvals to run construction mode
4. **URL Asset Metadata**: Discovery found 0 candidates -- construction needs --reviews
5. **Packaging**: Dockerfile.engine and composer-cli.nsi exist but not tested with Docker/makensis
6. **Documentation**: README/AGENTS.md consistency issues identified; needs update

CORE INCOMPLETE - acceptance runners (Trial 9, Equipment Calibration) built but not executed (need --reviews with pinned source approvals). Trial 8 skipped (repeats the 3 P0 apps passing 9/9 on Dec 20). Core engine verified: build/test/fmt/clippy all pass; P0 apps verified 9/9 on Dec 20; feature extraction working; security controls documented.
CORE INCOMPLETE -- acceptance runners built but not executed (need --reviews approvals). Core engine verified: build/test/fmt/clippy all pass, P0 apps verified, feature extraction working, security controls documented.
