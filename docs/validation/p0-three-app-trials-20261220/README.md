# P0 three-application trials — 2026-12-20

Development-acceptance evidence (not independent release certification;
`independent_release_certified` is false in every record).

## Verdict

3/3 applications passed, 3 repeat trials each (9/9 runs), via the unchanged
runner `tests/run_cross_registry_remaining.py` in graph construction mode
with `--reviews reviews.json` and per-app `--owner-authorization`
(round-3 attestations), model `qwen2.5:3b-instruct` (local Ollama).

| Application | Runs | Elapsed per run (s) |
|-------------|------|---------------------|
| number-to-words | 3/3 passed | 238.5, 233.7, 223.3 |
| roman-parity | 3/3 passed | 251.9, 233.3, 241.1 |
| entity-escape | 3/3 passed | 339.8, 325.1, 338.6 |

Each record asserts `published`, `polyglot_verified`, 2 runtime families,
5/5 graph cases, all graph node outputs independently verified, and full
component contract counts. Bundles were retained locally under
`test_output/trials/<app>/run-N/bundles/` and are intentionally not committed
(they contain generated upstream-derived sources and oracle request files).

## Contents

- `<app>/run-N/<app>.json` — runner record (status, proof, model, stage
  timing, fixture and component-contract hashes, authorization scope)
- `<app>/run-N/summary.json` — per-run summary (`live_applications_verified`)

## Execution notes

- Fresh output directory per run; short `C:\t\` staging used to avoid the
  Windows MAX_PATH limit during trials, results copied back afterwards.
- A stale `provider-access-block.json` from an earlier failed run was
  removed before trials; caches were pre-provisioned and reviewed, so no
  unreviewed network acquisition occurred.
- Docker Desktop daemon was started for containerized runtime
  materialization.
- No source, runner, reviews, cases, or attestation files were modified
  by the trials themselves. Reviewed cache digests matched the round-3
  attestations for all three apps.

## Scope

Owner-authorized isolated development acceptance only. Independent human
source/security certification (Issue #40) and 30-repository sign-off
(Issue #35) remain separate production-release gates.
