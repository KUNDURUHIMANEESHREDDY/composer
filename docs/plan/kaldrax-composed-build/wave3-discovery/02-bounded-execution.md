# Discovery Report — bounded-execution

Capability id: bounded-execution
Capability name: Bounded Execution Loop
Plan id: kaldrax-composed-build
Task id: t4
Wave: 3
Status: suitable candidate found
Discovery mode: read-only (no upstream build scripts executed)

## Candidate repository
- URL: https://github.com/jd/tenacity
- Exact commit SHA: 72a0d432ffbd14ef7f5d8d41798a3c296db53cfd (HEAD, depth-1 clone)
- Source inspected: yes (README.rst, LICENSE, pyproject.toml, tenacity/, tests/, doc/)
- Build scripts executed: no

## Relevant source modules
- tenacity/__init__.py — `Retrying` class, `retry` decorator, re-exports of stop/after/wait/retry/nap/before strategies
- tenacity/retry.py — `retry_base`, `retry_always`, `retry_never`, `retry_if_exception`, `retry_if_exception_type`, `retry_if_result`, `retry_all`, `retry_any` (retry predicate strategies)
- tenacity/stop.py — `stop_after_attempt`, `stop_after_delay`, `stop_never`, `stop_all`, `stop_any`, `stop_before_delay`, `stop_when_event_set` (stop conditions)
- tenacity/wait.py — `wait_fixed`, `wait_exponential`, `wait_exponential_jitter`, `wait_random_exponential`, `wait_chain`, `wait_combine`, `wait_incrementing`, `wait_none`, `wait_random` (backoff strategies)
- tenacity/after.py — `after_log`, `after_nothing`, `after_retry`
- tenacity/before.py — `before_log`, `before_nothing`
- tenacity/before_sleep.py — `before_sleep_log`, `before_sleep_nothing`
- tenacity/nap.py — `sleep`, `sleep_using_event`
- tenacity/_utils.py — internal helpers
- tenacity/tornadoweb.py — Tornado integration (optional)
- tenacity/asyncio/ — async retry support

Tests:
- tests/test_tenacity.py (91KB, comprehensive)
- tests/test_asyncio.py
- tests/test_after.py
- tests/test_issue_478.py
- tests/test_tornado.py
- tests/test_utils.py
- conftest-free; pyproject [tool.pytest.ini_options] filterwarnings configured

## License
Apache License 2.0 (LICENSE at repo root; pyproject `license = "Apache-2.0"`)

## Dependency list
- Runtime: none (pure Python standard library only)
- requires-python: >=3.10
- Optional: tornado>=6.0 (Tornado integration)
- Test/dev: pytest, trio, ruff, mypy, sphinx, reno, poethepoet

## Compatibility assessment
- Platform: Windows native supported (pure Python, no compiled extensions, CI cross-platform)
- Language: Python 3.10+. Fits Python runtime requirement; can be called from Rust via PyO3 or subprocess boundary.
- Runtime: in-process, synchronous/async, no network, no credentials. Offline/credential-free operation fully supported.
- Clean-room / external-capability-first: tenacity is independently maintained (Julien Danjou), not kaldrax.git. Interface is Python retry primitives, not copied from kaldrax. Apache-2.0 license permits reuse.
- Bounded execution: `stop_after_attempt(max_attempts)` hard-caps retries; `stop_after_delay` caps wall-clock; fail-closed semantics (re-raises last exception when stop reached).
- Durable evidence: tenacity itself is stateless (no persistence). Durable run evidence must be stored by Kaldrax via persistent-memory adapter (Kaldrax concern).
- Separate evaluator: tenacity retry predicates decide retry based on exception/result, but the "independent evaluator" role and verdict recording are Kaldrax-layer concerns (tenacity does not record evaluator verdicts or feedback).

Gap: tenacity provides bounded retry with stop/wait/retry strategies but no durable evidence store, no separate evaluator verdict recording, no budget_ms wall-clock enforcement (only stop_after_delay), no attempt-level output/error/feedback recording. These are Kaldrax-layer concerns built around tenacity.

## Interface description (exposed APIs)
- `Retrying(stop, wait, retry, before, after, before_sleep, reraise)` — configurable retry engine; `__call__(fn, *args, **kwargs)` runs fn with bounded retry
- `@retry(stop=..., wait=..., retry=...)` — decorator form
- `stop_after_attempt(max_attempt: int)` — stop after N attempts
- `stop_after_delay(max_delay: float)` — stop after wall-clock seconds
- `wait_fixed(seconds)`, `wait_exponential(multiplier, min, max)`, `wait_random_exponential(...)` — backoff
- `retry_if_exception_type(exc_types)`, `retry_if_result(predicate)` — retry predicates
- `RetryCallState` — attempt number, outcome, retry state exposed to callbacks

Mapping to Kaldrax `execution.run(task, max_retries, budget, evaluator)`: Kaldrax wraps `Retrying` with stop_after_attempt(max_retries+1) and stop_after_delay(budget_ms); evaluator feedback injected as retry predicate input; each attempt's output/error recorded by Kaldrax adapter (not by tenacity).

## Test evidence (existing tests in candidate)
- tests/test_tenacity.py — 91KB comprehensive test suite covering stop/wait/retry strategies, retry decorator, async, Tornado, edge cases
- tests/test_asyncio.py — async retry tests
- tests/test_after.py — after-strategy tests
- tests/test_issue_478.py — regression test
- tests/test_tornado.py — Tornado integration tests
- tests/test_utils.py — utility tests
- No build executed during discovery.

No acceptance-level tests for the Kaldrax `execution.*` interface exist in tenacity (expected: that interface is Kaldrax-authored glue).

## Selection rationale
- Requirement: bounded retry loop, independent evaluation, feedback-driven correction, retry limits, failure classification, durable execution evidence.
- tenacity is the canonical Python bounded-retry library (widely used, actively maintained), with hard-capped stop conditions (attempt count, wall-clock delay) and pluggable retry/wait/after/before strategies.
- Zero runtime dependencies, pure stdlib — easy to vendor/adapter in offline, credential-free Windows environment.
- Apache-2.0 license (permissive).
- Provides the retry-bounding primitive; evaluator/feedback/evidence persistence added by Kaldrax adapters calling persistent-memory.

## Compliance with clean-room / external-capability-first constraints
- Independent upstream: yes (jd), not kaldrax.git.
- No source copied from kaldrax.git: confirmed.
- Interface not copied from kaldrax: tenacity exposes Python retry strategies; Kaldrax `execution.*` interface is Kaldrax-authored.
- License recorded: Apache-2.0.
- No build scripts executed: confirmed.
- Builds in isolated/network-disabled runner: pure Python, no build step required.

## Verdict: SUITABLE (with Kaldrax adapter/evaluator/evidence layer)
