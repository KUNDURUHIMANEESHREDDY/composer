"""Native solver acceptance with controlled, independent dependency constraints."""
import importlib.util
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest
import zipfile

SCRIPT = Path(__file__).resolve().parents[1] / "scripts" / "resolve-native-dependencies.py"
SPEC = importlib.util.spec_from_file_location("native_resolver", SCRIPT)
resolver = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(resolver)


def wheel(root, name, version, dependencies=()):
    normalized = name.replace("-", "_")
    base = f"{normalized}-{version}"
    metadata = ("Metadata-Version: 2.1\nName: " + name + "\nVersion: " + version + "\n" +
                "".join("Requires-Dist: " + d + "\n" for d in dependencies) + "\n")
    with zipfile.ZipFile(root / f"{base}-py3-none-any.whl", "w") as z:
        z.writestr(f"{base}.dist-info/METADATA", metadata)
        z.writestr(f"{base}.dist-info/WHEEL", "Wheel-Version: 1.0\nRoot-Is-Purelib: true\nTag: py3-none-any\n")
        z.writestr(f"{base}.dist-info/RECORD", "")


class NativeResolutionTests(unittest.TestCase):
    def test_unsafe_input_refused(self):
        for ecosystem, req in [
            ("python", {"foo": "@https://example.com/x"}),
            ("python", {"foo": "bar"}),
            ("npm", {"foo": "git+https://example.com/x"}),
            ("npm", {"../foo": "1.0.0"}),
            ("go", {"example.org/../foo": "v1.0.0"}),
            ("cpp", {"foo": "--libs"}),
        ]:
            with self.subTest(ecosystem=ecosystem, req=req), self.assertRaises(ValueError):
                resolver.validate(ecosystem, req)

    def test_python_real_solver_transitive_and_conflict(self):
        with tempfile.TemporaryDirectory() as tmp:
            cache = Path(tmp)
            wheel(cache, "composer-alpha", "1.0.0", ["composer-beta>=1,<2"])
            wheel(cache, "composer-beta", "1.0.0")
            wheel(cache, "composer-beta", "2.0.0")
            wheel(cache, "composer-gamma", "1.0.0", ["composer-beta==2.0.0"])
            original = {p.name: resolver.digest(p) for p in cache.iterdir()}
            result = resolver.resolve("python", {"composer-alpha": "==1.0.0"}, cache)
            self.assertEqual({p["name"]: p["version"] for p in result["packages"]},
                             {"composer-alpha": "1.0.0", "composer-beta": "1.0.0"})
            with self.assertRaisesRegex(RuntimeError, "rejected resolution"):
                resolver.resolve("python", {"composer-alpha": "==1.0.0", "composer-gamma": "==1.0.0"}, cache)
            self.assertEqual(original, {p.name: resolver.digest(p) for p in cache.iterdir()})

    def test_direct_url_wheel_rejected_before_pip(self):
        with tempfile.TemporaryDirectory() as tmp:
            cache = Path(tmp)
            wheel(cache, "composer-alpha", "1.0.0", ["composer-beta @ https://example.invalid/a.whl"])
            with self.assertRaisesRegex(ValueError, "direct URL"):
                resolver.resolve("python", {"composer-alpha": "==1.0.0"}, cache)

    @unittest.skipUnless(shutil.which("pkg-config"), "pkg-config unavailable")
    def test_native_cpp_public_private_and_conflict(self):
        with tempfile.TemporaryDirectory() as tmp:
            cache = Path(tmp)
            for name, version, requires, private in [
                ("alpha", "1.0", "beta >= 1.0", "gamma >= 2.0"),
                ("beta", "1.2", "", ""), ("gamma", "2.1", "", "")
            ]:
                (cache / (name + ".pc")).write_text(
                    f"Name: {name}\nDescription: fixture\nVersion: {version}\nRequires: {requires}\nRequires.private: {private}\n", encoding="utf-8")
            result = resolver.resolve("cpp", {"alpha": ">= 1.0"}, cache)
            self.assertEqual({p["name"] for p in result["packages"]}, {"alpha", "beta", "gamma"})
            with self.assertRaises(RuntimeError):
                resolver.resolve("cpp", {"alpha": ">= 1.0", "beta": ">= 3.0"}, cache)

    @unittest.skipUnless(shutil.which("cargo"), "Cargo unavailable")
    def test_real_cargo_cached_registry_conflict(self):
        # Metadata resolution only: no downloaded code is compiled or executed.
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "src").mkdir()
            (root / "src" / "lib.rs").write_text("", encoding="utf-8")
            manifest = root / "Cargo.toml"
            base = '[package]\nname="composer-resolver-probe"\nversion="0.1.0"\nedition="2021"\n[dependencies]\n'
            manifest.write_text(base + 'itoa="=1.0.18"\n', encoding="utf-8")
            def cargo():
                return subprocess.run(["cargo", "tree", "--offline"], cwd=root,
                                      capture_output=True, text=True, timeout=60)
            seed = cargo()
            if seed.returncode:
                self.skipTest("reviewed itoa 1.0.18 metadata unavailable: " + seed.stderr[-300:])
            lock = root / "Cargo.lock"
            old = lock.read_bytes()
            manifest.write_text(base + 'itoa="1"\nserde_json="=1.0.154"\n', encoding="utf-8")
            positive = cargo()
            self.assertEqual(positive.returncode, 0, positive.stderr)
            text = lock.read_text(encoding="utf-8")
            self.assertIn('name = "itoa"\nversion = "1.0.18"', text)
            self.assertIn('name = "serde_json"', text)
            self.assertNotEqual(old, lock.read_bytes())
            accepted_lock = lock.read_bytes()
            helper = root / "helper"
            (helper / "src").mkdir(parents=True)
            (helper / "src/lib.rs").write_text("", encoding="utf-8")
            (helper / "Cargo.toml").write_text(base.replace("composer-resolver-probe", "helper")
                + 'itoa="=1.0.19"\n', encoding="utf-8")
            manifest.write_text(base + 'itoa="=1.0.18"\nhelper={path="helper"}\n', encoding="utf-8")
            negative = cargo()
            self.assertNotEqual(negative.returncode, 0)
            self.assertIn("failed to select a version", negative.stderr)
            self.assertEqual(accepted_lock, lock.read_bytes())


if __name__ == "__main__":
    unittest.main(verbosity=2)
