"""T11 acceptance: KALDRAX_BUILD_STATUS.md with final status INCOMPLETE.

Final status must be COMPLETE / INCOMPLETE / BLOCKED — never "production-ready"
without E2E evidence. Given acceptance runner capability checks + scenarios are
BLOCKED (stub not implemented), status reflects INCOMPLETE (E2E evidence gap).
Records component tests passed (97), acceptance runner blocked, overall E2E
evidence gap.
"""

import os
import re

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
# Accepted locations: dist/ first, then repo root.
CANDIDATES = [
    os.path.join(ROOT, "dist", "KALDRAX_BUILD_STATUS.md"),
    os.path.join(ROOT, "KALDRAX_BUILD_STATUS.md"),
]
ACCEPTANCE_RESULTS = os.path.join(ROOT, "tests", "ACCEPTANCE_RESULTS.md")


def _status_path():
    for p in CANDIDATES:
        if os.path.isfile(p):
            return p
    return None


def _final_status(text):
    """Return the value on the 'Final status:' line, else None."""
    m = re.search(r"Final status:\s*\*\*(COMPLETE|INCOMPLETE|BLOCKED)\*\*", text)
    if m:
        return m.group(1)
    m = re.search(r"Final status:\s*(COMPLETE|INCOMPLETE|BLOCKED)", text)
    return m.group(1) if m else None


def test_build_status_exists():
    assert _status_path() is not None, "KALDRAX_BUILD_STATUS.md missing (dist/ or repo root)"


def test_final_status_is_valid_and_incomplete():
    path = _status_path()
    assert path is not None
    text = open(path, "r", encoding="utf-8").read()
    status = _final_status(text)
    assert status in ("COMPLETE", "INCOMPLETE", "BLOCKED"), f"no valid final status line: {status!r}"
    assert status != "COMPLETE", "final status must not be COMPLETE without E2E evidence"
    assert status == "INCOMPLETE", f"expected INCOMPLETE (E2E evidence gap), got {status}"
    assert "production-ready" not in text.lower(), "must not claim production-ready without E2E evidence"


def test_status_records_component_tests_passed():
    path = _status_path()
    assert path is not None
    text = open(path, "r", encoding="utf-8").read()
    assert "97" in text, "should record component tests passed (97)"
    assert "component" in text.lower()


def test_status_records_acceptance_runner_blocked():
    path = _status_path()
    assert path is not None
    text = open(path, "r", encoding="utf-8").read()
    assert "blocked" in text.lower()
    assert "stub" in text.lower()


def test_status_records_e2e_evidence_gap():
    path = _status_path()
    assert path is not None
    text = open(path, "r", encoding="utf-8").read()
    assert "e2e" in text.lower() or "end-to-end" in text.lower()
    assert "gap" in text.lower()
