"""Static manifest admission must fail closed on conflicting dependency declarations."""
import importlib.util
from pathlib import Path
import tempfile
import unittest

SCRIPT = Path(__file__).resolve().parents[1] / "scripts" / "provision-discovered-manifest.py"
spec = importlib.util.spec_from_file_location("manifest", SCRIPT)
manifest = importlib.util.module_from_spec(spec)
spec.loader.exec_module(manifest)


class StaticManifestTests(unittest.TestCase):
    def test_backend_dynamic_dependencies_cannot_masquerade_as_empty_static_closure(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "pyproject.toml").write_text(
                '[project]\nname="quantity-words"\nversion="1.0.0"\ndependencies=[]\n'
                '[tool.setuptools.dynamic]\ndependencies={file=["requirements.txt"]}\n',
                encoding="utf-8",
            )
            (root / "requirements.txt").write_text("click>=8.0\n", encoding="utf-8")
            with self.assertRaisesRegex(ValueError, "dynamic"):
                manifest.static_requirements("python", root)

    def test_explicit_static_dependencies_remain_supported(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "pyproject.toml").write_text(
                '[project]\nname="quantity-words"\nversion="1.0.0"\n'
                'dependencies=["click>=8.0"]\n[tool.setuptools.dynamic]\n'
                'version={attr="quantity_words.__version__"}\n', encoding="utf-8"
            )
            requirements, evidence = manifest.static_requirements("python", root)
            self.assertEqual(requirements, {"click": ">=8.0"})
            self.assertEqual(evidence["path"], "pyproject.toml")


if __name__ == "__main__":
    unittest.main()
