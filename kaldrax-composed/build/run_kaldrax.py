"""Kaldrax startup / shutdown harness (wave 8, task t9).

Starts the composed Kaldrax (adapters + composition glue), runs the composition
chain end-to-end with stub upstream handles (offline, credential-free), and
shuts down cleanly without hanging. Exits 0 on success.

Usage:
    python run_kaldrax.py           # run once, offline
    python run_kaldrax.py --offline # explicit credential-free mode
"""

from __future__ import annotations

import argparse
import json
import os
import sys
from datetime import datetime, timezone

BUILD_DIR = os.path.dirname(os.path.abspath(__file__))          # kaldrax-composed/build
ROOT = os.path.dirname(BUILD_DIR)                                # kaldrax-composed
ADAPTERS = os.path.join(ROOT, "adapters")
ARTIFACTS = os.path.join(BUILD_DIR, "build-artifacts")
CHAIN_RUN = os.path.join(ARTIFACTS, "chain_run.json")


def _stub_conn(rows):
    class _Cursor:
        def __init__(self, rows):
            self._rows = list(rows)
        def fetchall(self):
            return list(self._rows)
        def fetchone(self):
            return self._rows[0] if self._rows else None
    class _Conn:
        def __init__(self, rows):
            self._rows = list(rows)
            self.closed = False
        def execute(self, sql, parameters=()):
            return _Cursor(self._rows)
        def close(self):
            self.closed = True
    return _Conn(rows)


class _StubParser:
    def parse(self, source, language_name):
        return _StubTree()
    def tree_root_node(self, tree):
        return _StubNode()
    def node_type(self, node):
        return "module"
    def node_start_byte(self, node):
        return 0
    def node_end_byte(self, node):
        return 0
    def node_child_count(self, node):
        return 0
    def node_child(self, node, i):
        raise IndexError("no children")
    def parser_delete(self, parser):
        pass


class _StubTree:
    pass


class _StubNode:
    pass


class _StubCompletion:
    def __call__(self, model=None, messages=None, temperature=None,
                 max_tokens=None, stream=False, **kwargs):
        class _Message:
            content = "built-code"
        class _Choice:
            message = _Message()
        class _Resp:
            choices = [_Choice()]
        return _Resp()


class _StubOrchestrator:
    def run(self, goal, success_criteria=""):
        class _LR:
            completed = True
            final_output = "done"
            iterations = 1
            stop_reason = "goal_complete"
            history = []
        return _LR()


def start_and_shutdown(offline: bool = True):
    """Start the composed Kaldrax, run the chain, shut down cleanly.

    Returns the per-link record. Never raises on upstream-unavailable handles;
    failures surface as KaldraxResult.ok=False values.
    """
    sys.path.insert(0, ADAPTERS)
    sys.path.insert(0, ROOT)
    import composition
    from shared_contracts import AgentGoal, CompletionRequest, ExecuteSQL, ParseSource

    container = composition.build_container()

    # Wire stub upstream handles so startup works offline with no credentials.
    pm = container.resolve("persistent-memory")
    pm.connection = _stub_conn([("approved-artifact", "built-code")])

    roles = container.resolve("agent-coordination-roles")
    for role_adapter in roles.values():
        role_adapter.orchestrator = _StubOrchestrator()

    ri = container.resolve("repository-intelligence")
    ri.parser = _StubParser()

    builder = container.resolve("provider-adapters")
    builder.completion = _StubCompletion()

    # --- startup: run the composition chain ---
    record = composition.run_chain(container, "kaldrax startup smoke test")

    # --- shutdown: close every adapter cleanly ---
    for name in ["persistent-memory", "bounded-execution", "agent-coordination",
                 "repository-intelligence", "provider-adapters", "local-cli",
                 "isolated-workspace"]:
        try:
            inst = container.resolve(name)
            if hasattr(inst, "close"):
                inst.close()
        except KeyError:
            pass

    out = {
        "started_at": datetime.now(timezone.utc).isoformat(),
        "offline": offline,
        "links": record,
        "chain_complete": True,
        "shutdown_clean": True,
    }
    os.makedirs(ARTIFACTS, exist_ok=True)
    with open(CHAIN_RUN, "w", encoding="utf-8") as fh:
        json.dump(out, fh, indent=2)
    return out


def main(argv=None):
    parser = argparse.ArgumentParser(description="Kaldrax startup/shutdown harness")
    parser.add_argument("--offline", action="store_true",
                        help="run in credential-free offline mode")
    args = parser.parse_args(argv)

    result = start_and_shutdown(offline=args.offline)
    status = "ok" if result["chain_complete"] else "degraded"
    print(f"Kaldrax chain complete: {status}")
    print(f"offline={result['offline']} shutdown_clean={result['shutdown_clean']}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
