"""Unit tests for Windows memory admission policy; no model is loaded."""
import importlib.util
import unittest
from pathlib import Path

source = Path(__file__).resolve().parents[1] / "crates/integration/src/semantic_memory.py"
spec = importlib.util.spec_from_file_location("semantic_memory", source)
memory = importlib.util.module_from_spec(spec)
spec.loader.exec_module(memory)

class MemoryAdmissionTests(unittest.TestCase):
    def test_low_memory_refuses_before_loading(self):
        with self.assertRaisesRegex(RuntimeError, "COMPOSER_MEMORY_PRESSURE"):
            memory.require_nightjar_headroom(lambda: 400 * 1024 * 1024)

    def test_boundary(self):
        memory.require_nightjar_headroom(lambda: memory.NIGHTJAR_MIN_FREE_BYTES)
        with self.assertRaises(RuntimeError):
            memory.require_nightjar_headroom(lambda: memory.NIGHTJAR_MIN_FREE_BYTES - 1)

    def test_unsupported_platform(self):
        memory.require_nightjar_headroom(lambda: None)

    def test_probe_failure_propagates(self):
        def broken():
            raise OSError("memory probe failed")
        with self.assertRaises(OSError):
            memory.require_nightjar_headroom(broken)

if __name__ == "__main__":
    unittest.main()
