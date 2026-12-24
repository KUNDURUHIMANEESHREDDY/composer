"""Contract tests for the local-cli (typer) adapter.

Failure modes covered:
  * DI: upstream Typer app injected, never constructed.
  * Normalization: CLICommand -> app(*args); CLIResult out (exit_code/stdout/stderr).
  * Error propagation: app failures translate to Kaldrax errors.
  * State management: exit_code/stdout length recorded per run.
  * Interface contract: declared upstream surface == source-grounded spec
    (fail closed).
"""

import sys

from local_cli_adapter import (
    CLICommand,
    CLIResult,
    LocalCLIAdapter,
    UPSTREAM_INTERFACE_SPEC,
)
from error_propagation import KaldraxError
from state_management import CapabilityState, StateStore

EXPECTED_SOURCE_SPEC = {
    "Typer.__init__": "(name=None, cls=None, invoke_without_command=False, "
    "no_args_is_help=False, callback=None, help=None, ..., add_completion=True, ...)",
    "Typer.command": "(...) -> Callable[[CommandFunctionType], CommandFunctionType]",
    "Typer.callback": "(...) -> Callable[[CommandFunctionType], CommandFunctionType]",
    "Typer.add_typer": "(typer_instance, ...) -> None",
    "Typer.__call__": "(*args, **kwargs) -> Any  (builds + invokes click Command)",
    "get_command": "(typer_instance) -> _click.Command",
}


class _StubApp:
    """Mirrors the real typer.Typer __call__ contract read from source."""

    def __init__(self, handler=None, should_raise=None, exit_code=0):
        self._handler = handler or (lambda *a, **k: None)
        self.should_raise = should_raise
        self.exit_code = exit_code
        self.calls = []

    def __call__(self, *args, **kwargs):
        self.calls.append((args, kwargs))
        if self.should_raise is not None:
            raise self.should_raise
        self._handler(*args, **kwargs)
        raise SystemExit(self.exit_code)


def test_di_injects_upstream_app():
    app = _StubApp()
    adapter = LocalCLIAdapter(app=app)
    assert adapter.app is app


def test_normalizes_command_to_cli_result():
    def handler(*args, **kwargs):
        sys.stdout.write(f"ran with {args}")
    app = _StubApp(handler=handler, exit_code=0)
    adapter = LocalCLIAdapter(app=app)
    result = adapter.run_command(CLICommand(app=app, args=("build", "--verbose")))
    assert result.ok is True
    cr = result.value
    assert isinstance(cr, CLIResult)
    assert cr.exit_code == 0
    assert "ran with ('build', '--verbose')" in cr.stdout
    assert app.calls == [(("build", "--verbose"), {})]


def test_nonzero_exit_code_reported_not_swallowed():
    app = _StubApp(exit_code=2)
    adapter = LocalCLIAdapter(app=app)
    result = adapter.run_command(CLICommand(app=app, args=("bad",)))
    assert result.ok is True
    assert result.value.exit_code == 2


def test_error_propagation_is_not_swallowed():
    class Boom(Exception):
        pass

    app = _StubApp(should_raise=Boom("click failure"))
    adapter = LocalCLIAdapter(app=app)
    result = adapter.run_command(CLICommand(app=app, args=("x",)))
    assert result.ok is False
    assert isinstance(result.error, KaldraxError)
    assert isinstance(result.error.__cause__, Boom)


def test_state_management_records_per_run():
    store = StateStore()
    state = CapabilityState(store, "local-cli", "run-1")
    app = _StubApp(exit_code=0)
    adapter = LocalCLIAdapter(app=app, state=state)
    adapter.run_command(CLICommand(app=app, args=("build",)))
    assert state.get("last_exit_code") == 0
    other = CapabilityState(store, "local-cli", "run-2")
    assert other.get("last_exit_code") is None


def test_interface_contract_matches_source_spec():
    assert UPSTREAM_INTERFACE_SPEC == EXPECTED_SOURCE_SPEC
