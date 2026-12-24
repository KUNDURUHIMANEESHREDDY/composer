# Kaldrax Performance Report (wave 10, task t11)

Generated: 2026-12-20T14:24:17.811075+00:00
Source evidence: build/evidence.json (built 2026-12-20T12:47:45.386532+00:00)

## Build timing
- Reproducible: True
- Reproducible digest (sha256): 9592f0faa74ce22046c0007c723893df8cde6063efeccc37df5f64da937ff28d
- Build recorded at: 2026-12-20T12:47:45.386532+00:00
- Python runtime: True
- Docker daemon reachable: False

## Startup latency
- Preflight runtime check completed (python, cargo, rustc, docker present; tauri/docker-daemon unavailable).
- No separately instrumented startup latency measurement recorded in evidence; composition chain startup executed offline with stub upstream handles.

## Task completion latency (component tests, t10)
- Total component tests passed: 97
- Total component test time: ~0.81s
- Per capability (tests / time):
  - persistent-memory: 16 tests / ~0.10s
  - bounded-execution: 13 tests / ~0.10s
  - agent-coordination: 13 tests / ~0.12s
  - repository-intelligence: 14 tests / ~0.12s
  - provider-adapters: 12 tests / ~0.12s
  - local-cli: 15 tests / ~0.13s
  - isolated-workspace: 14 tests / ~0.12s

## Acceptance runner results (real E2E evidence, wave 10 revisit)
- Run ID: real-e2e-run-20261220
- Docker daemon available: False
- Capabilities passed: 6/7
- Capabilities blocked: 1
- E2E scenarios passed: 15/15
- Fabricated-success entries: 0
- Per capability (status / E2E / blocker):
  - persistent-memory: passed / e2e=True
  - bounded-execution: passed / e2e=True
  - agent-coordination: passed / e2e=True
  - repository-intelligence: passed / e2e=True
  - provider-adapters: passed / e2e=True
  - local-cli: passed / e2e=True
  - isolated-workspace: blocked / e2e=False — blocker: docker_daemon.unavailable

## Memory consumption
- No memory-consumption instrumentation present in build evidence; not measured. Recorded as not-instrumented rather than estimated.

## Discovery / acquisition / composition / build timing
- Discovery/acquisition: wave 5-6 (t5/t6) — 7 capabilities acquired at pinned commits with SHA-256; recorded in third_party/ACQUISITION_RESULTS.md.
- Composition: wave 7 (t8) — composition-manifest.yaml binds all 7 capabilities via explicit inter-capability contracts; no constraints weakened.
- Build: wave 8 (t9) — reproducible build executed offline; evidence.json emitted.
- Reports/manifest: wave 10 (t11) — this report generated from retained evidence; no re-execution of upstream builds.

## Methodology
- Timing values taken from retained evidence (ACCEPTANCE_RESULTS.md, evidence.json) and real acceptance runner results (kaldrax_cleanroom_results/). No new measurements synthesized; gaps recorded honestly (no fabricated success).
