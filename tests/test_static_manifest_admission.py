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
    def test_duplicate_npm_dependency_keys_cannot_hide_runtime_requirements(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "package.json").write_text(
                '{"name":"example","dependencies":{"is-odd":"3.0.1"},"dependencies":{}}',
                encoding="utf-8",
            )
            with self.assertRaisesRegex(ValueError, "duplicate"):
                manifest.static_requirements("npm", root)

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

    def test_poetry_runtime_requirements_are_translated_without_dev_group(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "pyproject.toml").write_text(
                '[build-system]\nrequires=["poetry-core"]\nbuild-backend="poetry.core.masonry.api"\n'
                '[tool.poetry]\nname="example"\nversion="1.0"\n'
                '[tool.poetry.dependencies]\npython="^3.8"\nclick="^8.1.2"\nsix="1.17.0"\n'
                '[tool.poetry.group.dev.dependencies]\npytest="^7.4"\n', encoding="utf-8")
            requirements, evidence = manifest.static_requirements("python", root)
            self.assertEqual(requirements, {"click": ">=8.1.2,<9.0.0", "six": "==1.17.0"})
            self.assertEqual(evidence["python_requires"], ">=3.8,<4.0.0")

    def test_poetry_rejects_ambiguous_or_nonregistry_runtime_declarations(self):
        header = ('[build-system]\nrequires=["poetry-core"]\n'
                  'build-backend="poetry.core.masonry.api"\n')
        cases = [
            '[tool.poetry.dependencies]\npython="^3.8"\nclick={git="https://example.invalid/repo"}\n',
            '[tool.poetry.dependencies]\npython="^3.8"\nclick="^7 || ^8"\n',
            '[tool.poetry.dependencies]\npython="^3.8"\nclick={version="8.1.2",optional=true}\n',
            '[tool.poetry.dependencies]\npython="^3.8"\n[tool.poetry.group.extra.dependencies]\nclick="8.1.2"\n',
            '[tool.poetry.dependencies]\npython="^3.8"\n[project]\nname="example"\ndependencies=[]\n',
            '[tool.poetry.dependencies]\npython="^3.8"\n[tool.poetry.source]\nname="other"\n',
            '[tool.poetry.dependencies]\npython="^3.8"\nfoo_bar="1.0"\nfoo-bar="2.0"\n',
        ]
        for data in cases:
            with self.subTest(data=data), tempfile.TemporaryDirectory() as tmp:
                root = Path(tmp)
                (root / "pyproject.toml").write_text(header+data, encoding="utf-8")
                with self.assertRaises(ValueError):
                    manifest.static_requirements("python", root)

    def test_standalone_setuptools_cfg_static_requirements(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "setup.cfg").write_text(
                "[metadata]\nname = example\nversion = 1.0\n"
                "[options]\ninstall_requires =\n    click>=8.0\n    six==1.17.0\n"
                "python_requires = >=3.8,<4\n", encoding="utf-8")
            requirements, evidence = manifest.static_requirements("python", root)
            self.assertEqual(requirements, {"click": ">=8.0", "six": "==1.17.0"})
            self.assertEqual(evidence["path"], "setup.cfg")
            self.assertEqual(evidence["python_requires"], ">=3.8,<4")

    def test_setuptools_cfg_rejects_dynamic_or_conflicting_dependencies(self):
        for body, extra in [
            ("[options]\ninstall_requires = file: requirements.in\n", None),
            ("[options]\ninstall_requires = click\n[options.extras_require]\nextra = six\n", None),
            ("[options]\ninstall_requires = click\ninstall_requires = six\n", None),
            ("[DEFAULT]\ninstall_requires = click\n[options]\n", None),
            ("[options]\ninstall_requires = click\n", "setup.py"),
            ("[options]\ninstall_requires = click\n", "requirements.txt"),
            ("[options]\ninstall_requires = click\n", "pyproject.toml"),
        ]:
            with self.subTest(body=body, extra=extra), tempfile.TemporaryDirectory() as tmp:
                root = Path(tmp)
                (root / "setup.cfg").write_text(body, encoding="utf-8")
                if extra:
                    (root / extra).write_text("", encoding="utf-8")
                with self.assertRaises(ValueError):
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
