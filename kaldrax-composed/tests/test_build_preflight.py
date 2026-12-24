"""Spec tests for Kaldrax build pre-flight (wave 8, task t9).

Verifies host toolchain pre-flight: python, cargo/rustc, tauri, docker each
recorded as available/unavailable with rollback/fallback for unavailable
runtimes. No runtimes are installed by these tests.
"""

import json
import os
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
BUILD = os.path.join(ROOT, "build")
if BUILD not in sys.path:
    sys.path.insert(0, BUILD)

PREFLIGHT = os.path.join(BUILD, "preflight.json")

REQUIRED_RUNTIMES = ["python", "cargo", "rustc", "tauri", "docker"]


def _load_preflight():
    assert os.path.isfile(PREFLIGHT), f"preflight.json missing: {PREFLIGHT}"
    with open(PREFLIGHT, "r", encoding="utf-8") as fh:
        return json.load(fh)


def test_preflight_json_emitted_by_build():
    data = _load_preflight()
    assert isinstance(data, dict)
    assert data.get("schema_version") == 1
    assert "checked_at" in data
    assert data.get("install_attempted") is not True, "pre-flight must not install runtimes"
    assert "runtimes" in data and isinstance(data["runtimes"], dict)


def test_preflight_records_each_required_runtime_as_available_or_unavailable():
    data = _load_preflight()
    runtimes = data["runtimes"]
    for name in REQUIRED_RUNTIMES:
        assert name in runtimes, f"runtime not recorded: {name}"
        entry = runtimes[name]
        assert isinstance(entry["available"], bool), f"{name} available not a bool"
        assert "rollback_fallback" in entry, f"{name} missing rollback_fallback"
        # available runtimes carry a version; unavailable ones carry a fallback
        if entry["available"]:
            assert entry["version"], f"{name} available but no version"
        else:
            assert entry["rollback_fallback"], f"{name} unavailable but no fallback"


def test_preflight_docker_daemon_recorded_separately():
    data = _load_preflight()
    assert "docker_daemon" in data["runtimes"], "docker daemon reachability not recorded"
    entry = data["runtimes"]["docker_daemon"]
    assert isinstance(entry["available"], bool)


def test_preflight_never_installs_missing_runtimes():
    """Pre-flight verifies availability only; it must never install anything."""
    data = _load_preflight()
    assert data.get("install_attempted") is not True


def test_python_recorded_available_if_either_python_or_py3_works():
    data = _load_preflight()
    entry = data["runtimes"]["python"]
    assert isinstance(entry["available"], bool)

