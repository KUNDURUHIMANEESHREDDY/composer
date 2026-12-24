# Discovery Report — local-cli

Capability id: local-cli
Capability name: Local CLI (Offline Runs, Memory Search, Review, Evidence)
Plan id: kaldrax-composed-build
Task id: t4
Wave: 3
Status: suitable candidate found
Discovery mode: read-only (no upstream build scripts executed)

## Candidate repository
- URL: https://github.com/fastapi/typer
- Exact commit SHA: 22c3b597b15ea3d154108adaff709ac3de299fcb (HEAD, depth-1 clone)
- Source inspected: yes (README.md, LICENSE, pyproject.toml, typer/, tests/, docs/, docs_src/)
- Build scripts executed: no

## Relevant source modules
typer/typer/:
- typer/main.py — `Typer` class, `command()`, `callback()`, `install_completion`, `main()` entry, `except_hook`
- typer/core.py — `TyperArgument`, `TyperOption`, `TyperCommand`, `TyperGroup`, `CommandInfo`, `DEFAULT_MARKUP_MODE`, `MarkupMode`
- typer/models.py — `ArgumentInfo`, `OptionInfo`, `ParameterInfo`, `CommandFunctionType`, `TyperInfo`, `Required`, `Default`
- typer/params.py — `Argument`, `Option`, parameter declaration helpers
- typer/cli.py — CLI bootstrap, `typer` entry point
- typer/testing.py — `CliRunner` (invoke CLI commands, capture stdout/stderr/exit_code)
- typer/utils.py — `get_params_from_function`, `get_group_from_module`, `get_command_name`
- typer/completion.py — shell completion
- typer/colors.py, typer/rich_utils.py — styling
- typer/exceptions.py — `DeveloperException`, `Abort`, `Exit`
- typer/_coercion.py, typer/_typing.py, typer/_param_types.py — type resolution/coercion

Tests:
- tests/test_core.py, tests/test_others.py, tests/test_types.py, tests/test_annotated.py, tests/test_coercion.py, tests/test_progress_bar.py, tests/test_termui.py, tests/test_type_conversion.py, tests/test_cli/, tests/test_completion/, tests/test_tutorial/, tests/test_win_console.py, tests/test_exit_errors.py, etc.
- conftest.py, utils.py

## License
MIT License (LICENSE at repo root; pyproject `license = "MIT"`, `license-files = ["LICENSE"]`)

## Dependency list
- pydantic >=2.5.3
- shellingham >=1.3.0
- rich >=13.8.0
- annotated-doc >=0.0.2
- colorama; platform_system == 'Windows' (Windows console support)
requires-python: >=3.11
Click is vendored/internal (typer/_click/) — not a runtime dependency.

## Compatibility assessment
- Platform: Windows native supported (colorama for Windows, test_win_console.py, CI cross-platform)
- Language: Python 3.11+. Fits Python runtime requirement.
- Runtime: in-process CLI framework, no network, no credentials. Offline/credential-free operation fully supported. Commands executed via subprocess (Kaldrax-layer) — typer itself does not execute host commands.
- Clean-room / external-capability-first: typer is independently maintained (Sebastián Ramírez / Tiangolo), not kaldrax.git. Interface is declarative CLI framework (decorators + type hints), not copied from kaldrax. MIT license permits reuse.
- Windows console: colorama dependency and test_win_console.py indicate explicit Windows support.
- Offline: typer runs entirely offline; command execution (subprocess) is Kaldrax-layer.

Gap: typer is a CLI definition framework, not a full `cli.run/memory_search/review/evidence` application. Kaldrax `cli.*` interface must be implemented as a typer-based application calling persistent-memory/bounded-execution/repository-intelligence/provider-adapters/isolated-workspace adapters. typer provides `CliRunner` for testing CLI invocations (captures exit_code/stdout/stderr — maps to Kaldrax cli_output).

## Interface description (exposed APIs)
- `Typer(...)` — CLI app instance; `.command(name=None, ...)` decorator to register commands
- `typer.command(...)` / `typer.argument(...)` / `typer.option(...)` — parameter declaration
- `typer.run(function)` — quick single-command CLI
- `typer.exit(code)`, `typer.abort()`, `typer.echo(message)`, `typer.prompt(...)`, `typer.confirm(...)`, `typer.secho(...)`, `typer.style(...)`
- `CliRunner().invoke(app, args, ...) -> Result` — test invocation; `result.exit_code`, `result.stdout`, `result.stderr` (maps to Kaldrax cli_output)
- `install_completion(...)`, `main(app, ...)` — CLI bootstrap

Mapping to Kaldrax `cli.*`:
- cli.run(command, args, offline) → subprocess or CliRunner.invoke wrapping the Kaldrax command registry (Kaldrax-layer command dispatch)
- cli.memory_search(query, project_id) → typer command calling persistent-memory adapter
- cli.review(target) → typer command calling bounded-execution/persistent-memory review
- cli.evidence(run_id) → typer command calling bounded-execution.get_evidence

## Test evidence (existing tests in candidate)
- tests/test_core.py — core Typer behavior
- tests/test_others.py — miscellaneous
- tests/test_types.py, test_annotated.py, test_coercion.py, test_type_conversion.py — type/param tests
- tests/test_progress_bar.py, tests/test_termui.py — UI tests
- tests/test_win_console.py — Windows console tests
- tests/test_exit_errors.py — error handling
- tests/test_cli/, tests/test_completion/, tests/test_tutorial/ — CLI/completion/tutorial tests
- pytest suite; pyproject [dependency-groups] dev includes tests
- No build executed during discovery.

No acceptance-level tests for the Kaldrax `cli.*` interface exist in typer (expected: that interface is Kaldrax-authored glue).

## Selection rationale
- Requirement: Windows native CLI for task execution, project inspection, memory search, approval/review, run history, evidence retrieval; offline/credential-free.
- typer is the standard modern Python CLI framework (FastAPI author), type-hint based, with `CliRunner` for testing (exit_code/stdout/stderr capture maps to Kaldrax cli_output), explicit Windows support (colorama + test_win_console), zero-network operation.
- MIT license (permissive). Python 3.11+. Windows-compatible.

## Compliance with clean-room / external-capability-first constraints
- Independent upstream: yes (fastapi/tiangolo), not kaldrax.git.
- No source copied from kaldrax.git: confirmed.
- Interface not copied from kaldrax: typer exposes Typer/CliRunner/decorators; Kaldrax `cli.*` interface is Kaldrax-authored.
- License recorded: MIT.
- No build scripts executed: confirmed.
- Builds in isolated/network-disabled runner: pure Python, no build step required.

## Verdict: SUITABLE (with Kaldrax command-dispatch application layer)
