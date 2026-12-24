# Discovery Report — provider-adapters

Capability id: provider-adapters
Capability name: Provider Adapters (Model Provider Interface)
Plan id: kaldrax-composed-build
Task id: t4
Wave: 3
Status: suitable candidate found
Discovery mode: read-only (no upstream build scripts executed)

## Candidate repository
- URL: https://github.com/BerriAI/litellm
- Exact commit SHA: 92e8285a7e92fdfb300419b406d6c397b00ceebd (HEAD, depth-1 clone)
- Source inspected: yes (README.md, LICENSE, pyproject.toml, litellm/, tests/, AGENTS.md)
- Build scripts executed: no

## Relevant source modules
Core SDK (litellm/):
- litellm/__init__.py — `completion()`, `acompletion()`, `embedding()`, `aembedding()`, `text_completion()`, `image_generation()`, `rerank()`, `moderation()`, `model_list()`, `set_credentials`, `set_verbose`, `register_model`, `drop_params`
- litellm/llms/ — provider-specific implementations (anthropic, openai, gemini, bedrock, azure, cohere, etc.)
- litellm/litellm_core_utils/ — shared prompt templates, model info, cost map, providers map
- litellm/proxy/ — AI Gateway proxy server (optional, not needed for SDK adapter use)
- litellm/cost/ — model cost/context-window data (model_prices_and_context_window.json)
- litellm/router_*/ — routing/load-balancing (optional)
- litellm/types/ — type definitions

Tests: tests/ directory present (unit/e2e per litellm conventions); AGENTS.md documents test quality gates.

## License
MIT License (LICENSE at repo root; pyproject `license = "MIT"`, `license-files = ["LICENSE"]`). Note: `litellm/enterprise/` directory (if present) under separate license; core SDK is MIT.

## Dependency list (pyproject.toml [project.dependencies])
- fastuuid>=0.14.0,<1.0 (python<3.15)
- filelock>=3.16.1,<5
- httpx[http2]>=0.28.0,<1.0
- openai>=2.20.0,<4.0.0
- python-dotenv>=1.0.0,<2.0
- pyyaml>=6.0.3,<7.0
- packaging>=24.0
- importlib-metadata>=8.0.0,<9.0
- tiktoken>=0.8.0,<1.0 (python<3.14), >=0.12.0 (3.14), >=0.14.0 (>=3.15)
- tokenizers>=0.21.0,<1.0
- huggingface-hub>=0.34.0,<3.0
- click>=8.0.0,<9.0
- jinja2>=3.1.6,<4.0
- aiohttp>=3.14.2,<4.0
- anyio>=4.14.0,<5.0
- async-timeout>=4.0.3,<6.0 (python<3.11)
- pydantic>=2.11.0,<3.0.0 (python<3.14), >=2.12.0 (3.14), >=2.14.0 (>=3.15)
- pydantic-settings>=2.14.1,<3.0
- jsonschema>=4.0.0,<5.0
- boto3>=1.43.117,<2.0
- cachetools>=7.1.1,<8.0
- certifi>=2026.10.19
- typing-extensions>=4.13.0,<5.0

requires-python: >=3.10, <3.16

Optional extras (proxy): sqlalchemy, alembic, psycopg, redis, fastapi, uvicorn, opentelemetry, etc. (not needed for core SDK adapter).

## Compatibility assessment
- Platform: Windows supported (pure Python; pywin32 not required for core SDK; some optional proxy deps are unix-only)
- Language: Python 3.10–3.15. Fits Python runtime requirement; callable from Rust via PyO3 or subprocess boundary.
- Runtime: SDK makes HTTP calls to LLM providers. Core operation does NOT require credentials for local/offline models (e.g., Ollama via openai-compatible endpoint). However, most providers require network + credentials — Kaldrax "credential-free offline mode" means Kaldrax must route through local/offline provider (Ollama) or short-circuit; litellm itself does not guarantee offline operation for remote providers.
- Clean-room / external-capability-first: litellm is independently maintained (BerriAI), not kaldrax.git. Interface is unified OpenAI-format LLM SDK, not copied from kaldrax. MIT license permits reuse.
- Timeouts: litellm supports `timeout` param on completion calls; timeout handling must be verified at integration.
- Offline/credential-free: works with local providers (Ollama, LM Studio) via OpenAI-compatible endpoint with no credentials; remote providers need API keys (not persisted per Kaldrax requirement — Kaldrax adapter must not persist secrets).
- Fail-closed: litellm raises exceptions on provider errors; Kaldrax adapter maps to `timeout|unavailable|credential_required|offline` errors (not fabricated output).

Gap: litellm is a full AI gateway/proxy with many optional deps; Kaldrax needs only the adapter interface (invoke/configure/health/list_providers). Kaldrax should use the SDK subset (completion/acompletion + model list + credentials) and avoid the proxy stack. Local-model support via Ollama-compatible endpoint must be verified at integration.

## Interface description (exposed APIs)
SDK (litellm/__init__.py):
- `completion(model, messages, ..., timeout=..., ...) -> ModelResponse` — invoke provider (sync)
- `acompletion(model, messages, ..., timeout=..., ...) -> ModelResponse` — invoke provider (async)
- `embedding(model, input, ...) -> EmbeddingResponse`
- `model_list() -> list` — list available models
- `set_credentials(**keys)` — configure provider credentials (in-memory; Kaldrax must not persist)
- `register_model(...)` — register custom model
- `drop_params(...)` — parameter filtering

Mapping to Kaldrax `adapter.*`:
- adapter.invoke(provider, model, input, timeout_ms) → litellm.completion(model=model, messages=input, timeout=timeout_ms/1000)
- adapter.configure(provider, config) → litellm.set_credentials + optional model registration (config_handle = provider identifier)
- adapter.health(provider) → litellm.completion with minimal ping (or custom health check); Kaldrax-layer
- adapter.list_providers() → litellm.model_list() + provider map (Kaldrax-layer offline_capable flag)

## Test evidence (existing tests in candidate)
- tests/ directory present at repo root (unit tests per litellm/test conventions)
- AGENTS.md documents test quality gates (test_quality_gate.py, mutation testing target >90% kill rate)
- Specific test files not enumerated (large test suite; read-only discovery did not enumerate all)
- No build executed during discovery.

No acceptance-level tests for the Kaldrax `adapter.*` interface exist in litellm (expected: that interface is Kaldrax-authored glue).

## Selection rationale
- Requirement: configurable model provider adapter, common interface, timeout handling, error recovery, local model support, credential-free offline mode.
- litellm is the most widely adopted unified LLM provider SDK (100+ providers, OpenAI-format interface), actively maintained (BerriAI/Y Combinator), with `completion`/`acompletion` + `timeout` + `model_list` + `set_credentials`.
- Supports local/offline providers (Ollama, LM Studio) via OpenAI-compatible endpoint — fits credential-free offline mode when routed through local provider.
- MIT license (permissive). Python 3.10+. Windows-compatible.

## Compliance with clean-room / external-capability-first constraints
- Independent upstream: yes (BerriAI), not kaldrax.git.
- No source copied from kaldrax.git: confirmed.
- Interface not copied from kaldrax: litellm exposes completion/embedding/model_list; Kaldrax `adapter.*` interface is Kaldrax-authored.
- License recorded: MIT.
- No build scripts executed: confirmed.
- Builds in isolated/network-disabled runner: pure Python; offline use requires local provider (Ollama) reachable without network.

## Verdict: SUITABLE (SDK subset only; local/offline provider routing by Kaldrax)
