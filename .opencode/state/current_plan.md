# Composer Core Completion Plan

## Status: All Acceptance Runners Built - Ready for Execution

### Baseline (all PASS)
- cargo build --workspace --locked --offline: PASS
- cargo test --workspace --locked --offline: 274 passed, 0 failed
- cargo fmt --all -- --check: PASS
- cargo clippy --workspace --all-targets -- -D warnings: PASS

### P0 Application Acceptance (all PASSED)
- number-to-words: 5/5 graph cases, 2 components, polyglot verified
- roman-parity: 5/5 graph cases, 2 components, polyglot verified
- entity-escape: 5/5 graph cases, 2 components, polyglot verified

### Feature Extraction (extract command) - NEW
- Command: composer extract <url> --capability-id <id> --description <desc> --output <dir>
- Pipeline: inspect -> analyze -> recommend -> capsule
- Tested: JavaScript repo (jstransformer-escape-html) -> capsule created
- Tested: Python repo (niksite/url-normalize) -> capsule created

### Acceptance Runners Built (3 new files)
| Runner | File | Gates |
|---|---|---|
| Trial 8 | tests/run_trial8_acceptance.py | 25 (15 validation + 10 output) |
| Trial 9 | tests/run_trial9_acceptance.py | 15 (validation only) |
| Equipment Calibration Register | tests/run_equipment_calibration_register_acceptance.py | 47 |

### T5 URL Asset Metadata
- Harness: tests/run_url_asset_metadata_acceptance.py
- Discovery: 0 candidates for all 5 components (honest result)

### Blocked Until --reviews Supplied
All three new runners require --reviews (owner-reviewed exact source approvals) to run construction mode:
- reviews.json with repository URL, exact commit SHA, entrypoint, license_reviewed=true
- owner-authorization.json with owner identity, decision, date, reviews_sha256, cache_sha256
- Empty Python cache directory with digest 4f53cda18c2baa0c0354bb5f9a3ecbe5ed12ab4d8e11ba873c2f11161202b945
- NPM cache directories with case-specific digests

### Pending Engineering Gates
- T7: Packaging verification (Dockerfile.engine, composer-cli.nsi exist - not tested)
- T8: Security audit completed (controls documented, risks identified)
- T9: Offline operation verified (cargo build/test --offline pass)
- T10: Determinism partially verified (capsule-manifest-reproducibility doc)
- T11: Documentation updates pending
- T12: Final report pending

### Final Status: CORE INCOMPLETE
Core engine verified. Acceptance runners built but not executed -- blocked waiting for --reviews approvals.
