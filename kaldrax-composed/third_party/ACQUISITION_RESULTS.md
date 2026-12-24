# ACQUISITION RESULTS — wave-5 task t6 (delta retry)

plan_id: kaldrax-composed-build
task_id: t6
wave: 5
depends_on: [t5] (satisfied)
context_cluster: wave5-acquisition

Scope: verification/provenance/caching only for 7 already-cloned capability source trees. No re-clone, no build execution, no host package install.

## Summary

| # | capability-id | capability | status | commit_sha | license | sha256 | dep_closure_count |
|---|---|---|---|---|---|---|---|
| 1 | persistent-memory | rusqlite | acquired | 4bb1677afb1cbce971dc95cf396ace6c04bfd3b2 | MIT | 6E936452286AB1CDF002C2C9A199424B8098AA232B4C6871AEC124B7E45E0A7F | 16 |
| 2 | bounded-execution | tenacity | acquired | 72a0d432ffbd14ef7f5d8d41798a3c296db53cfd | Apache-2.0 | 224F5C3B17F466306B34A1FCCF6E010CF884B1ED8B90CA6CD857CFBC60987F88 | 3 |
| 3 | agent-coordination | agentloop | acquired | 1a32fb161c49607a9c6bbd2c5b67a25d08f5b4eb | MIT | 4509367678E3D7533B0DE686E1875636C22446B370310767CC7510F06E58CB9F | 3 |
| 4 | repository-intelligence | tree-sitter | acquired | dd909459af39a0dabdbbf3762626f5bbd10bd7bb | MIT | 7C4C6812E55DCD2E65EFDF1BFFD7ECD915CE3B040371F7320ACCEF4141C498B2 | 36 |
| 5 | provider-adapters | litellm | acquired | 92e8285a7e92fdfb300419b406d6c397b00ceebd | MIT | C9385B98B84975C655714A251BA4DC8ED9B82266494E4EC1B4AC81A325DD210E | 23 |
| 6 | local-cli | typer | acquired | 22c3b597b15ea3d154108adaff709ac3de299fcb | MIT | BAC33B3DAC57C84D251CB9FBAFDAA62C316F8DD564D8A7F6B2EE9684496CCCA1 | 5 |
| 7 | isolated-workspace | docker-py | acquired | 5eb575b01de0dee1e72294b4f70e02056eef331c | Apache-2.0 | E70F228A5CAC750639906116B437A1ECD31DF151BA30DC0FD7152CED14859691 | 3 |

All 7 acquired, 0 failed, 0 blocked.

## Per-capability detail

### 1. persistent-memory — rusqlite (MIT)
- Repo: https://github.com/rusqlite/rusqlite
- Commit: 4bb1677afb1cbce971dc95cf396ace6c04bfd3b2 (HEAD matches authorized)
- SHA-256: 6E936452286AB1CDF002C2C9A199424B8098AA232B4C6871AEC124B7E45E0A7F
- Direct runtime deps: bitflags, fallible-iterator, fallible-streaming-iterator, smallvec, libsqlite3-sys (bundled SQLite offline build)
- Optional: jiff, time, chrono, serde_json, csv, url, uuid, hashlink, rusqlite-macros
- Bundled SQLite offline build: yes (via libsqlite3-sys bundled feature)
- Build evidence: not-executed on host
- Test results: not-executed

### 2. bounded-execution — tenacity (Apache-2.0)
- Repo: https://github.com/jd/tenacity
- Commit: 72a0d432ffbd14ef7f5d8d41798a3c296db53cfd (HEAD matches authorized)
- SHA-256: 224F5C3B17F466306B34A1FCCF6E010CF884B1ED8B90CA6CD857CFBC60987F88
- Direct runtime deps: none (pure Python, zero runtime deps)
- Test: pytest, tornado>=6.0
- Doc: reno, sphinx
- Dev: poethepoet, pytest, tornado, ruff, mypy, sphinx, reno, trio
- Build evidence: not-executed on host
- Test results: not-executed

### 3. agent-coordination — agentloop (MIT)
- Repo: https://github.com/luckeyfaraday/athena-loops
- Commit: 1a32fb161c49607a9c6bbd2c5b67a25d08f5b4eb (HEAD matches authorized)
- SHA-256: 4509367678E3D7533B0DE686E1875636C22446B370310767CC7510F06E58CB9F
- Direct runtime deps: none (core harness zero runtime deps)
- Optional: anthropic>=0.40, openai>=1.66, mcp>=1.0
- Dev: pytest>=8
- Build evidence: not-executed on host
- Test results: not-executed

### 4. repository-intelligence — tree-sitter (MIT)
- Repo: https://github.com/tree-sitter/tree-sitter
- Commit: dd909459af39a0dabdbbf3762626f5bbd10bd7bb (HEAD matches authorized)
- SHA-256: 7C4C6812E55DCD2E65EFDF1BFFD7ECD915CE3B040371F7320ACCEF4141C498B2
- Direct runtime deps: 33 crates (anstyle, anyhow, bstr, cc, clap, regex, serde, walkdir, etc.)
- Internal crates: tree-sitter (lib), config, generate, highlight, loader, tags, language
- Separate grammar acquisitions: test/fixtures/test_grammars/*/grammar.js (multiple grammars)
- Build evidence: not-executed on host
- Test results: not-executed

### 5. provider-adapters — litellm (MIT)
- Repo: https://github.com/BerriAI/litellm
- Commit: 92e8285a7e92fdfb300419b406d6c397b00ceebd (HEAD matches authorized)
- SHA-256: C9385B98B84975C655714A251BA4DC8ED9B82266494E4EC1B4AC81A325DD210E
- Direct runtime deps: 23 packages incl. httpx, openai, pydantic, jsonschema, boto3, huggingface-hub, tokenizers, tiktoken, etc.
- Heavy transitive footprint: boto3, huggingface-hub, tokenizers
- Optional extras: proxy, cli, grpc, google, bedrock-realtime, mlflow, mcp, stt-*, etc.
- enterprise/ directory has separate license
- Build evidence: not-executed on host (no pip install / maturin build)
- Test results: not-executed

### 6. local-cli — typer (MIT)
- Repo: https://github.com/fastapi/typer
- Commit: 22c3b597b15ea3d154108adaff709ac3de299fcb (HEAD matches authorized)
- SHA-256: BAC33B3DAC57C84D251CB9FBAFDAA62C316F8DD564D8A7F6B2EE9684496CCCA1
- Direct runtime deps: pydantic>=2.5.3, shellingham>=1.3.0, rich>=13.8.0, annotated-doc>=0.0.2, colorama (Windows)
- Dev: pytest, mypy, ruff, coverage, etc.
- Docs: mkdocstrings, pillow, etc.
- Build evidence: not-executed on host
- Test results: not-executed

### 7. isolated-workspace — docker-py (Apache-2.0)
- Repo: https://github.com/docker/docker-py
- Commit: 5eb575b01de0dee1e72294b4f70e02056eef331c (HEAD matches authorized)
- SHA-256: E70F228A5CAC750639906116B437A1ECD31DF151BA30DC0FD7152CED14859691
- Direct runtime deps: requests>=2.26.0, urllib3>=1.26.0, pywin32>=304 (win32)
- Optional: paramiko (ssh), websocket-client
- Dev: pytest, coverage, ruff
- Build evidence: not-executed on host
- Test results: not-executed

## Artifacts produced

Per capability under `kaldrax-composed/third_party/{capability-id}/`:
- `provenance.json` — original repo URL, commit SHA, file identities, SHA-256 hash, license, dependency closure, build evidence (not-executed), test results (not-executed)
- `hash-verification.json` — SHA-256 confirmation with fail-closed semantics

Aggregate:
- `kaldrax-composed/third_party/ACQUISITION_RESULTS.md` — this summary

## Cache

Source trees already on disk at `kaldrax-composed/third_party/{capability-id}/`. Recorded as cache location in each provenance.json. No new artifacts copied; working trees are the cache.

## Security posture

- No upstream build scripts executed on host
- No pip install / cargo build executed on host
- No arbitrary code installed on host
- All 7 HEAD commits match authorized pinned commits — no unexpected source changes
- Fail-closed semantics recorded in each hash-verification.json
- kallrax.git not acquired; composer/ and kaldrax-reference/ not modified

## Failures

None. All 7 capabilities acquired and verified.
