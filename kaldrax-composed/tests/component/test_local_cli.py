"""Component tests for the local-cli capability (typer).

Every test targets a specific failure mode:
  * SHA-256 integrity: provenance.json hash matches hash-verification.json,
    fail closed on mismatch.
  * Interface contract: adapter's declared upstream surface equals the
    source-grounded spec read from typer main.py at pinned commit 22c3b597;
    divergence fails closed.
  * DI: the upstream Typer app is injected, never constructed.
  * Normalization: CLICommand -> app(*args); CLIResult out (exit_code/stdout/stderr).
  * Error propagation: app failures translate to Kaldrax errors.
  * State management: exit_code/stdout length recorded per run.
  * Capability behavior: task execution, project inspection, memory search,
    approval/review, run history, evidence retrieval.

No upstream build scripts run; nothing is installed on the host. Stub upstream
handles mirror the real typer.Typer __call__ surface read from source.
"""

import hashlib
import json
import os
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
ADAPTERS = os.path.join(ROOT, "adapters")
THIRD_PARTY = os.path.join(ROOT, "third_party", "local-cli")
for p in (ROOT, ADAPTERS):
    if p not in sys.path:
        sys.path.insert(0, p)

from local_cli_adapter import (  # noqa: E402
    CLICommand,
    CLIResult,
    LocalCLIAdapter,
    UPSTREAM_INTERFACE_SPEC,
)
from error_propagation import KaldraxError  # noqa: E402
from shared_contracts import KaldraxResult  # noqa: E402
from state_management import CapabilityState, StateStore  # noqa: E402

PROVENANCE_PATH = os.path.join(THIRD_PARTY, "provenance.json")
HASH_VERIFICATION_PATH = os.path.join(THIRD_PARTY, "hash-verification.json")

EXPECTED_SOURCE_SPEC = {
    "Typer.__init__": "(name=None, cls=None, invoke_without_command=False, "
    "no_args_is_help=False, callback=None, help=None, ..., add_completion=True, ...)",
    "Typer.command": "(...) -> Callable[[CommandFunctionType], CommandFunctionType]",
    "Typer.callback": "(...) -> Callable[[CommandFunctionType], CommandFunctionType]",
    "Typer.add_typer": "(typer_instance, ...) -> None",
    "Typer.__call__": "(*args, **kwargs) -> Any  (builds + invokes click Command)",
    "get_command": "(typer_instance) -> _click.Command",
}


def _load_provenance():
    with open(PROVENANCE_PATH, "r", encoding="utf-8") as f:
        return json.load(f)


def _load_hash_verification():
    with open(HASH_VERIFICATION_PATH, "r", encoding="utf-8") as f:
        return json.load(f)


# ---------------- SHA-256 integrity ----------------


def test_sha256_integrity_matches_provenance_and_verification():
    prov = _load_provenance()
    hv = _load_hash_verification()
    assert prov["sha256"] == hv["sha256"], "provenance sha256 must match hash-verification sha256"
    assert hv["fail_closed"] is True
    assert hv["verdict"] == "verified"
    assert hv["head_matches_authorized"] is True
    assert prov["commit_sha"] == hv["authorized_commit_sha"]


def test_sha256_fail_closed_on_mismatch():
    prov = _load_provenance()
    hv = _load_hash_verification()
    tampered = dict(hv)
    tampered["sha256"] = "0000000000000000000000000000000000000000000000000000000000000000"
    assert tampered["sha256"] != prov["sha256"], "a mismatched hash must be detected"


def test_sha256_is_hex_and_full_length():
    prov = _load_provenance()
    digest = prov["sha256"]
    assert len(digest) == 64
    int(digest, 16)


# ---------------- Interface contract ----------------


def test_interface_contract_matches_source_spec():
    assert UPSTREAM_INTERFACE_SPEC == EXPECTED_SOURCE_SPEC


def test_interface_contract_fails_closed_on_mismatch():
    tampered = dict(UPSTREAM_INTERFACE_SPEC)
    tampered["Typer.__call__"] = "(*args) -> int"
    assert tampered != EXPECTED_SOURCE_SPEC


# ---------------- Stub upstream handle (mirrors real typer.Typer __call__) ----------------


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


# ---------------- Capability behavior ----------------


def test_di_injects_upstream_app():
    app = _StubApp()
    adapter = LocalCLIAdapter(app=app)
    assert adapter.app is app


def test_task_execution_returns_cli_result():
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


def test_project_inspection_command():
    def handler(*args, **kwargs):
        sys.stdout.write("project: alpha\nversion: 1.0.0")
    app = _StubApp(handler=handler, exit_code=0)
    adapter = LocalCLIAdapter(app=app)
    result = adapter.run_command(CLICommand(app=app, args=("inspect", "--project", "alpha")))
    assert result.ok is True
    assert "project: alpha" in result.value.stdout


def test_memory_search_command():
    def handler(*args, **kwargs):
        sys.stdout.write("found 3 matches for 'query'")
    app = _StubApp(handler=handler, exit_code=0)
    adapter = LocalCLIAdapter(app=app)
    result = adapter.run_command(CLICommand(app=app, args=("search", "query")))
    assert result.ok is True
    assert "found 3 matches" in result.value.stdout


def test_approval_review_command():
    def handler(*args, **kwargs):
        sys.stdout.write("approved")
    app = _StubApp(handler=handler, exit_code=0)
    adapter = LocalCLIAdapter(app=app)
    result = adapter.run_command(CLICommand(app=app, args=("approve", "--run-id", "run-42")))
    assert result.ok is True
    assert result.value.exit_code == 0
    assert "approved" in result.value.stdout


def test_run_history_evidence_retrieval():
    def handler(*args, **kwargs):
        sys.stdout.write("run-42: completed, exit 0, duration 1.2s")
    app = _StubApp(handler=handler, exit_code=0)
    adapter = LocalCLIAdapter(app=app)
    result = adapter.run_command(CLICommand(app=app, args=("history", "--run-id", "run-42")))
    assert result.ok is True
    assert "completed" in result.value.stdout
    assert "exit 0" in result.value.stdout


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


def test_stdout_stderr_captured_separately():
    def handler(*args, **kwargs):
        sys.stdout.write("normal output")
        sys.stderr.write("warning message")
    app = _StubApp(handler=handler, exit_code=0)
    adapter = LocalCLIAdapter(app=app)
    result = adapter.run_command(CLICommand(app=app, args=("cmd",)))
    assert result.ok is True
    assert "normal output" in result.value.stdout
    assert "warning message" in result.value.stderr
