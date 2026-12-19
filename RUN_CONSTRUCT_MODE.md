# Running Construct Mode for P0 Cases

## Current Status

All three P0 cases have had **at least one successful construct trial**:

| Case | Successful Trial | Status | Trials Needed (of 3 authorized) |
|------|-----------------|--------|--------------------------------|
| number-to-words | Trial 05 âœ… | `docs/validation/number-to-words-trial-05-success-20261208/result.json` | 2 more |
| roman-parity | Trial 04 âœ… | `docs/validation/roman-parity-trial-04-success-20261208/result.json` | 2 more |
| entity-escape | Trial H14 âœ… | `docs/validation/html-trial-h14-success-20261208/result.json` | 2 more |

## Prerequisites for Running Construct Mode

### 1. Reviews JSON File (`reviews.json`)
Must contain for each case:
```json
{
  "case-name": {
    "python_image_id": "sha256:168d3a5d10f2152f8e8d77b6843ac82c22a846cfefeef7afdf9aa630404e82a7",
    "node_image_id": "sha256:4e5e4d771c83a7427bf92fa7706b43a3bb0e0374ff2583319a4af2e46e05e694",
    "approved_sources": [
      {"repository": "https://github.com/...", "commit": "40-char-hex", "entrypoint": "...", "license_reviewed": true}
    ],
    "manifest_provisioning": {
      "python_cache": "/absolute/path/to/empty-python-cache",
      "npm_cache": "/absolute/path/to/case-npm-cache"
    }
  }
}
```

### 2. Owner Authorization JSON (`owner-attestation.json`)
Must contain:
```json
{
  "scope": "owner-authorized-development",
  "owner": "actual-owner-identity",
  "decision": "authorize-isolated-development",
  "date": "2026-12-XX",
  "reviews_sha256": "SHA256-of-reviews.json-bytes",
  "evidence": "description of reviewed sources and limitations",
  "cache_sha256": {
    "case-name": {
      "python_cache": "4f53cda18c2baa0c0354bb5f9a3ecbe5ed12ab4d8e11ba873c2f11161202b945",
      "npm_cache": "CASE-SPECIFIC-NPM-CACHE-DIGEST"
    }
  }
}
```

### 3. Cache Directories
- **Python cache**: Empty directory with digest `4f53cda18c2baa0c0354bb5f9a3ecbe5ed12ab4d8e11ba873c2f11161202b945`
- **NPM caches**: Real npm caches (`_cacache/` layout â€” the provisioner runs
  `npm ci --offline --cache <cache>`, so a hand-extracted `node_modules/` tree
  does NOT work) built by `scripts/build_reviewed_caches.py` from
  registry.npmjs.org at the exact pinned versions below, sha512-integrity
  verified. Digests of the 2026-12-19 rebuild on this machine (original cache
  bytes are unrecoverable: `_cacache` index entries carry timestamps, so any
  rebuild on any machine yields a new digest and needs a fresh attestation):
  - number-to-words: `d3a14e71acc44bbcfecdc03a9e1a91e1ffc2ba587473c7c4c3c66c41ab8fdbe3`
  - roman-parity: `fe33d7582e46922f6b11fe506c8de90bf464944cccc9c821dd24bd6779410769`
  - entity-escape: `6fa2a38c1128e77a707bcf71e9a81eb30b3224925ca30cf33619d2bc1a66526b`

Pinned package versions per case:

**number-to-words:** is-finite@1.1.0, is-integer@1.0.7, parse-int@1.0.3

**roman-parity:** is-even@1.0.0, is-buffer@1.1.6, is-number@3.0.0, is-odd@0.1.2, kind-of@3.2.2

**entity-escape:** jstransformer-escape-html@1.1.0, escape-html@1.0.3

Check all prerequisites first: `python scripts/dev-preflight.py` (cargo, git,
Docker daemon, Ollama + qwen2.5:3b-instruct, built exe, reviews hash, cache
digests, attestations). Use a SHORT output path (e.g. `C:/composer-caches/trials/r2`):
with `--retain-bundles` the runner snapshots caches under the output dir, and
the `_cacache` sha512 paths exceed the Windows 260-char MAX_PATH under long
output paths such as `docs/validation/<case>-.../`.

## Command to Run

```bash
cd composer-main
python tests/run_cross_registry_remaining.py \
  target/debug/composer-discovered-graph.exe \
  ./new-report-dir \
  --reviews ./reviews.json \
  --owner-authorization ./owner-attestation.json \
  --case number-to-words \
  --case roman-parity \
  --case entity-escape \
  --retain-bundles
```

## Verification

After each trial, check:
1. `result.json` has `"status": "passed"`
2. `"published": true`
3. `"graph_cases_passed": 5`
4. `"component_contracts_passed": [3, 3]`
5. `"all_graph_node_outputs_independently_verified": true`
6. Bundle retained in `bundles/<case>-<random>/published/`

## Notes

- Each trial consumes one authorization; authorization files are single-use
- The `--retain-bundles` flag keeps publications after all assertions pass
- Run trials sequentially; each takes ~5-10 minutes
- Ollama must be running with `qwen2.5:3b-instruct` model
- Docker must be available for runtime containers

## Example: Running Single Case

```bash
python tests/run_cross_registry_remaining.py \
  target/debug/composer-discovered-graph.exe \
  ./report-roman-2 \
  --reviews ./reviews.json \
  --owner-authorization ./roman-parity-attestation.json \
  --case roman-parity \
  --retain-bundles
```

## Cache Creation Script

The canonical builder is `scripts/build_reviewed_caches.py`: it populates real npm caches (`npm cache add` at the pinned versions, sha512 integrity verified against registry metadata) in `C:/composer-caches/` and prints each cache's runner digest for a fresh owner attestation. The former root-level builders (`build_npm_caches*.py`, `create_*cache*.py`, `create_all_caches.py`) were deleted 2026-12-19: they extracted tarballs into `node_modules/`, a layout the provisioner never consumes, and their digest could never match (verified experimentally).