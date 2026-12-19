# Running Construct Mode for P0 Cases

## Current Status

All three P0 cases have had **at least one successful construct trial**:

| Case | Successful Trial | Status | Trials Needed (of 3 authorized) |
|------|-----------------|--------|--------------------------------|
| number-to-words | Trial 05 ✅ | `docs/validation/number-to-words-trial-05-success-20261208/result.json` | 2 more |
| roman-parity | Trial 04 ✅ | `docs/validation/roman-parity-trial-04-success-20261208/result.json` | 2 more |
| entity-escape | Trial H14 ✅ | `docs/validation/html-trial-h14-success-20261208/result.json` | 2 more |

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
- **NPM caches**: Must match exact digests per case:
  - number-to-words: `2dca91d487e3dc1c7947bb098dcae121a2fbb6f75ad42d1e5584d43b9440f84d`
  - roman-parity: `cb72e2d1f742c9650a4c802dadccc4a411beaa1477d587456c27cfee930cfde8`
  - entity-escape: `1bd4d6c7b34f8d8de649c34c498e007e66f8a3e6fddf2dd2878aa7184ad04fef`

## NPM Cache Structure Required

Each NPM cache must contain `node_modules/` with exact package versions:

**number-to-words:**
- node_modules/is-finite@1.1.0
- node_modules/is-integer@1.0.7
- node_modules/parse-int@1.0.3

**roman-parity:**
- node_modules/is-even@1.0.0
- node_modules/is-buffer@1.1.6
- node_modules/is-number@3.0.0
- node_modules/is-odd@0.1.2
- node_modules/kind-of@3.2.2

**entity-escape:**
- node_modules/jstransformer-escape-html@1.1.0
- node_modules/escape-html@1.0.3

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

A helper script exists at `create_npm_caches_final.py` that downloads exact tarballs from npm registry and verifies digests. Run it first to create cache directories in `C:/composer-caches/`.