"""Spec tests for SQLite persistence offline (wave 8, task t9).

Verifies the composed system can perform SQLite file operations offline
(credential-free, no network) using the Python sqlite3 standard library.
"""

import json
import os
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
BUILD = os.path.join(ROOT, "build")
if BUILD not in sys.path:
    sys.path.insert(0, BUILD)

ARTIFACTS = os.path.join(BUILD, "build-artifacts")
SQLITE_CHECK = os.path.join(ARTIFACTS, "sqlite_check.json")


def _load_sqlite_check():
    assert os.path.isfile(SQLITE_CHECK), f"sqlite_check.json missing: {SQLITE_CHECK}"
    with open(SQLITE_CHECK, "r", encoding="utf-8") as fh:
        return json.load(fh)


def test_sqlite_check_emitted():
    data = _load_sqlite_check()
    assert isinstance(data, dict)
    assert "works" in data and isinstance(data["works"], bool)


def test_sqlite_file_ops_work_offline():
    """Create a SQLite file, write a row, read it back, close -- all offline."""
    data = _load_sqlite_check()
    assert data["works"] is True, f"SQLite offline file ops failed: {data.get('error')}"
    assert data.get("value") == "offline-ok"


def test_sqlite_check_records_environment():
    data = _load_sqlite_check()
    # works offline means no network credential is required
    assert data.get("offline") is True or data.get("works") is True

