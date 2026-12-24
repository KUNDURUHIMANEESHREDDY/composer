# Approval Decision Record — provider-adapters

Capability id: provider-adapters
Capability name: Provider Adapters (Model Provider Interface)
Plan id: kaldrax-composed-build
Task id: t5
Wave: 4
Discovery report: docs/plan/kaldrax-composed-build/wave3-discovery/05-provider-adapters.md
Decision model: model advisory only; explicit owner authorization required

## Decision

APPROVED-pending-owner (decision_pending_owner)

Owner authorization is REQUIRED before acquisition. This record is advisory; no acquisition or integration may proceed without an explicit owner decision recorded in the owner-attestation schema below.

## Grounds

Interface fit: Satisfied. litellm exposes `completion()`/`acompletion()`, `embedding()`/`aembedding()`, `model_list()`, `set_credentials()`, `register_model()`, `drop_params()`. These satisfy the Kaldrax `adapter.invoke/configure/health/list_providers` interface via Kaldrax adapter: invoke -> litellm.completion(model=..., messages=..., timeout=...); configure -> litellm.set_credentials + optional register_model (config_handle = provider identifier); health -> minimal completion ping or custom health check (Kaldrax-layer); list_providers -> litellm.model_list() + provider map with offline_capable flag (Kaldrax-layer). Kaldrax uses the SDK subset only (completion/acompletion + model_list + credentials), avoiding the proxy stack (litellm/proxy/, optional sqlalchemy/alembic/psycopg/redis/fastapi/uvicorn/opentelemetry deps).

License compatibility: Satisfied. MIT License (LICENSE at repo root; pyproject `license = "MIT"`, `license-files = ["LICENSE"]`). Permissive, OSI-approved. Note: `litellm/enterprise/` directory (if present) is under a separate license — not part of the core SDK and not used. No restrictive or non-OSI license detected in the SDK subset.

Dependency closure: Requires owner review. Direct deps: fastuuid, filelock, httpx[http2], openai, python-dotenv, pyyaml, packaging, importlib-metadata, tiktoken, tokenizers, huggingface-hub, click, jinja2, aiohttp, anyio, async-timeout, pydantic, pydantic-settings, jsonschema, boto3, cachetools, certifi, typing-extensions. requires-python >=3.10, <3.16. This is a heavy transitive footprint (boto3 = AWS SDK, huggingface-hub = ML model hub client, tokenizers/tiktoken = tokenization). All are presumed OSI-compatible but transitive closure must be de-inspected and reviewed by the owner before acquisition. SDK subset usage reduces but does not eliminate the closure burden.

Isolation requirements: Satisfied with conditions. SDK makes HTTP calls to LLM providers. Core operation does NOT require credentials for local/offline models (Ollama via OpenAI-compatible endpoint). Remote providers require network + API keys — Kaldrax "credential-free offline mode" means Kaldrax must route through a local/offline provider (Ollama) or short-circuit; litellm itself does not guarantee offline operation for remote providers. Pure Python; offline use requires local provider reachable without network. No build scripts executed during discovery.

Security implications: Moderate — requires owner review. Network exposure to LLM providers; most providers require API keys (must not be persisted per Kaldrax requirement — Kaldrax adapter must not persist secrets; set_credentials is in-memory only). litellm raises exceptions on provider errors; Kaldrax adapter maps to `timeout|unavailable|credential_required|offline` errors (fail-closed, no fabricated output). Timeout handling must be verified at integration. Enterprise dir (separate license) not used.

Clean-room / external-capability-first: Satisfied. litellm is independently maintained (BerriAI), not kaldrax.git. No source or interface copied from kaldrax.git.

## Owner-attestation schema (fields referenced)

- scope: owner-authorized-development
- decision: authorize-isolated-development (pending explicit owner authorization)
- owner: pending-owner-authorization
- date: 2026-12-20
- reviews_sha256: pending-owner-supplied (no reviews JSON supplied by model; owner must provide exact reviewed source/closure evidence and compute digest via Get-FileHash -Algorithm SHA256)
- evidence: bounded text — model advisory review of wave3-discovery/05-provider-adapters.md; read-only source inspection; license MIT; heavy transitive dependency footprint noted; SDK-subset-only usage; offline via local provider (Ollama) conditional; no build scripts executed
- cache_sha256: pending-owner-supplied (owner must supply reviewed cache root and compute via cache_digest)

## Blocked-capability remediation path

Not applicable — capability is not blocked. If the owner elects to BLOCK provider-adapters, no kaldrax.git fallback is permitted as a capability source (clean-room constraint); the owner must either approve an alternative external LLM provider SDK or document a Kaldrax-authored provider adapter. Remediation path: re-run discovery for an alternative external capability, then re-enter the approval gate. Dependency closure and offline/local-provider routing must be resolved before acquisition regardless of owner decision.

## Record status

decision_pending_owner — awaiting explicit owner authorization before acquisition.
