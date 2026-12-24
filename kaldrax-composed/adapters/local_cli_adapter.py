"""Adapter for the local-cli capability (typer).

Maps the real typer.Typer surface (read from
kaldrax-composed/third_party/local-cli/typer/main.py at pinned commit
22c3b597) onto the Kaldrax CLICommand/CLIResult contracts.

Upstream interface surface (verified against source):
    Typer(name=None, cls=None, invoke_without_command=False, no_args_is_help=False,
          callback=None, help=None, ... , add_completion=True,
          rich_markup_mode=DEFAULT_MARKUP_MODE, ...)
    Typer.command(...) -> decorator
    Typer.callback(...) -> decorator
    Typer.add_typer(typer_instance, ...) -> None
    Typer.__call__(*args, **kwargs) -> Any   # builds + invokes the click Command
    get_command(typer_instance) -> _click.Command

The upstream Typer app is injected through the constructor so the adapter is
injectable and testable without typer/click installed. typer is never imported
at module import time.
"""

from __future__ import annotations

import io
import sys
from typing import Any, Callable, Optional

from error_propagation import AdapterError, translate
from shared_contracts import CLICommand, CLIResult, KaldraxResult
from state_management import CapabilityState, StateStore

# Ground-truth upstream interface, read from the acquired typer source. The
# contract test fails closed if this diverges from what the adapter calls.
UPSTREAM_INTERFACE_SPEC: dict[str, str] = {
    "Typer.__init__": "(name=None, cls=None, invoke_without_command=False, "
    "no_args_is_help=False, callback=None, help=None, ..., add_completion=True, ...)",
    "Typer.command": "(...) -> Callable[[CommandFunctionType], CommandFunctionType]",
    "Typer.callback": "(...) -> Callable[[CommandFunctionType], CommandFunctionType]",
    "Typer.add_typer": "(typer_instance, ...) -> None",
    "Typer.__call__": "(*args, **kwargs) -> Any  (builds + invokes click Command)",
    "get_command": "(typer_instance) -> _click.Command",
}


class LocalCLIAdapter:
    """Wrap a typer.Typer app behind the Kaldrax command/result contract."""

    def __init__(
        self,
        app: Any = None,
        *,
        state: Optional[CapabilityState] = None,
        store: Optional[StateStore] = None,
        correlation_id: str = "local-cli",
    ) -> None:
        self._app = app
        self._state = state or CapabilityState(store or StateStore(), "local-cli", correlation_id)

    @property
    def app(self) -> Any:
        if self._app is None:
            import typer  # type: ignore[import-not-found]

            self._app = typer.Typer()
        return self._app

    @app.setter
    def app(self, value: Any) -> None:
        self._app = value

    def run_command(self, command: CLICommand) -> KaldraxResult[CLIResult]:
        """Invoke the injected typer app with ``command.args`` and normalize.

        stdout/stderr are captured. A non-zero exit or raised exception is
        translated to a CLIResult / Kaldrax error, never swallowed.
        """
        app = command.app or self.app
        stdout = io.StringIO()
        stderr = io.StringIO()
        old_out, old_err = sys.stdout, sys.stderr
        sys.stdout, sys.stderr = stdout, stderr
        exit_code = 0
        try:
            app(*command.args)
        except SystemExit as exc:
            exit_code = int(exc.code or 0)
        except BaseException as exc:  # noqa: BLE001
            sys.stdout, sys.stderr = old_out, old_err
            return KaldraxResult.err(
                translate(exc, capability_id="local-cli")
            )
        finally:
            sys.stdout, sys.stderr = old_out, old_err

        result = CLIResult(
            exit_code=exit_code,
            stdout=stdout.getvalue(),
            stderr=stderr.getvalue(),
        )
        self._state.set("last_exit_code", result.exit_code)
        self._state.set("last_stdout_len", len(result.stdout))
        return KaldraxResult.ok_value(result)


class _StubTyper:
    """Test double mirroring typer.Typer's __call__ contract."""

    def __init__(self, handler: Optional[Callable[..., Any]] = None) -> None:
        self._handler = handler or (lambda *a, **k: None)

    def __call__(self, *args: Any, **kwargs: Any) -> Any:
        return self._handler(*args, **kwargs)
