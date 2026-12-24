"""Spec tests for clean startup/shutdown and offline operation (wave 8, task t9).

Verifies run_kaldrax.py starts the composed Kaldrax (adapters + composition
glue), runs the composition chain end-to-end with stub upstream handles
(offline, credential-free), and shuts down cleanly without hanging.
"""

import json
import os
import subprocess
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
BUILD = os.path.join(ROOT, "build")
if BUILD not in sys.path:
    sys.path.insert(0, BUILD)

RUN_KALDRAX = os.path.join(BUILD, "run_kaldrax.py")
CHAIN_RUN = os.path.join(BUILD, "build-artifacts", "chain_run.json")


def test_run_kaldrax_harness_exists():
    assert os.path.isfile(RUN_KALDRAX), f"run_kaldrax.py missing: {RUN_KALDRAX}"


def test_run_kaldrax_starts_and_exits_cleanly():
    """run_kaldrax.py must start, run the chain, shut down, and exit 0 without hanging."""
    result = subprocess.run(
        [sys.executable, RUN_KALDRAX],
        capture_output=True, text=True, timeout=60,
    )
    assert result.returncode == 0, f"run_kaldrax.py exited {result.returncode}: {result.stderr}"
    assert "chain complete" in result.stdout.lower() or "shutdown" in result.stdout.lower(), result.stdout


def test_run_kaldrax_chain_run_emitted():
    """A run of the composition chain is recorded as a build artifact."""
    assert os.path.isfile(CHAIN_RUN), f"chain_run.json missing: {CHAIN_RUN}"
    with open(CHAIN_RUN, "r", encoding="utf-8") as fh:
        data = json.load(fh)
    assert isinstance(data, dict)
    assert "links" in data, "chain run should record per-link outcomes"


def test_offline_operation_credential_free():
    """The composed system runs basic capability checks with no API keys / network."""
    result = subprocess.run(
        [sys.executable, RUN_KALDRAX, "--offline"],
        capture_output=True, text=True, timeout=60,
    )
    assert result.returncode == 0, f"offline run failed: {result.stderr}"
    assert "offline" in result.stdout.lower(), result.stdout

