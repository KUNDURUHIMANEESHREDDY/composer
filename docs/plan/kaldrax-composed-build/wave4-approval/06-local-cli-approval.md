# Approval Decision Record — local-cli

Capability id: local-cli
Capability name: Local CLI (Offline Runs, Memory Search, Review, Evidence)
Plan id: kaldrax-composed-build
Task id: t5
Wave: 4
Discovery report: docs/plan/kaldrax-composed-build/wave3-discovery/06-local-cli.md
Decision model: model advisory only; explicit owner authorization required

## Decision

APPROVED-pending-owner (decision_pending_owner)

Owner authorization is REQUIRED before acquisition. This record is advisory; no acquisition or integration may proceed without an explicit owner decision recorded in the owner-attestation schema below.

## Grounds

Interface fit: Satisfied. typer exposes `Typer` class, `.command()` decorator, `typer.argument`/`typer.option`, `typer.run()`, `typer.exit`/`typer.abort`/`typer.echo`/`typer.prompt`/`typer.confirm`/`typer.secho`/`typer.style`, and `CliRunner().invoke(app, args)` returning `Result` with `exit_code`/`stdout`/`stderr` (maps to Kaldrax cli_output). These satisfy the Kaldrax `cli.run/memory_search/review/evidence` interface via a Kaldrax command-dispatch application layer: cli.run -> subprocess or CliRunner.invoke wrapping Kaldrax command registry; cli.memory_search -> typer command calling persistent-memory adapter; cli.review -> typer command calling bounded-execution/persistent-memory review; cli.evidence -> typer command calling bounded-execution.get_evidence. typer is a CLI definition framework, not a full application — the Kaldrax `cli.*` interface is Kaldrax-authored glue.

License compatibility: Satisfied. MIT License (LICENSE at repo root; pyproject `license = "MIT"`, `license-files = ["LICENSE"]`). Permissive, OSI-approved. No restrictive or non-OSI license detected.

Dependency closure: Satisfied. Direct deps: pydantic >=2.5.3, shellingham >=1.3.0, rich >=13.8.0, annotated-doc >=0.0.2, colorama (Windows only). requires-python >=3.11. Click is vendored/internal (typer/_click/) — not a runtime dependency. All are standard Python packages; no unacceptable infrastructure detected.

Isolation requirements: Satisfied. In-process CLI framework; no network, no credentials. Offline/credential-free operation fully supported. Command execution via subprocess is Kaldrax-layer; typer itself does not execute host commands. Windows native supported (colorama for Windows console, test_win_console.py, CI cross-platform). Pure Python, no build step required; builds in isolated/network-disabled runner. No build scripts executed during discovery.

Security implications: Low risk. CLI definition framework only; no credentials; no network. Subprocess command execution is Kaldrax-layer and must be sandboxed/isolated by Kaldrax (isolated-workspace adapter). CliRunner captures stdout/stderr/exit_code for testing — no host command execution by typer itself.

Clean-room / external-capability-first: Satisfied. typer is independently maintained (Sebastián Ramírez / Tiangolo), not kaldrax.git. No source or interface copied from kaldrax.git.

## Owner-attestation schema (fields referenced)

- scope: owner-authorized-development
- decision: authorize-isolated-development (pending explicit owner authorization)
- owner: pending-owner-authorization
- date: 2026-12-20
- reviews_sha256: pending-owner-supplied (no reviews JSON supplied by model; owner must provide exact reviewed source/closure evidence and compute digest via Get-FileHash -Algorithm SHA256)
- evidence: bounded text — model advisory review of wave3-discovery/06-local-cli.md; read-only source inspection; license MIT; dependency closure satisfied; no build scripts executed
- cache_sha256: pending-owner-supplied (owner must supply reviewed cache root and compute via cache_digest)

## Blocked-capability remediation path

Not applicable — capability is not blocked. If the owner elects to BLOCK local-cli, no kaldrax.git fallback is permitted as a capability source (clean-room constraint); the owner must either approve an alternative external CLI framework or document a Kaldrax-authored CLI application. Remediation path: re-run discovery for an alternative external capability, then re-enter the approval gate.

## Record status

decision_pending_owner — awaiting explicit owner authorization before acquisition.
