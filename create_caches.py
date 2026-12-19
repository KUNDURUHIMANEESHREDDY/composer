#!/usr/bin/env python3
"""
Create the npm and python cache directories with exact structures
to match the digests from the authorization files.
"""
import json, hashlib, tempfile, shutil, os, tarfile, urllib.request, base64
from pathlib import Path

def cache_digest(src):
    """Compute the cache digest for a directory."""
    entries = []
    src = Path(src)
    for path in sorted(src.rglob('*')):
        if path.is_file() and not path.is_symlink():
            relative = path.relative_to(src)
            with path.open('rb') as f:
                file_hash = hashlib.sha256()
                for chunk in iter(lambda: f.read(65536), b''):
                    file_hash.update(chunk)
            entries.append([relative.as_posix(), file_hash.hexdigest()])
    return hashlib.sha256(json.dumps(sorted(entries), separators=(',', ':'), ensure_ascii=True).encode()).hexdigest()

def download_and_extract(tarball_url, integrity, dest_dir, package_name):
    """Download npm tarball and extract to dest_dir/node_modules/package_name/"""
    print(f"  Downloading {tarball_url}")
    with tempfile.NamedTemporaryFile(suffix='.tgz', delete=False) as tmp:
        try:
            urllib.request.urlretrieve(tarball_url, tmp.name)
            # Verify integrity (sha512)
            with open(tmp.name, 'rb') as f:
                content = f.read()
                actual_hash = base64.b64encode(hashlib.sha512(content).digest()).decode()
                expected_hash = integrity.replace('sha512-', '')
                if actual_hash != expected_hash:
                    print(f"  WARNING: Integrity mismatch! Expected {expected_hash[:20]}..., got {actual_hash[:20]}...")
            
            # Extract
            with tempfile.TemporaryDirectory() as extract_tmp:
                with tarfile.open(tmp.name, 'r:gz') as tar:
                    tar.extractall(extract_tmp)
                # Find the package directory
                extracted = Path(extract_tmp)
                for item in extracted.iterdir():
                    if item.is_dir():
                        target = dest_dir / "node_modules" / item.name
                        shutil.move(str(item), str(target))
                        print(f"  Extracted to {target}")
                        break
        finally:
            os.unlink(tmp.name)

# Target digests from authorization files
TARGETS = {
    "number-to-words": {
        "python": "4f53cda18c2baa0c0354bb5f9a3ecbe5ed12ab4d8e11ba873c2f11161202b945",
        "npm": "2dca91d487e3dc1c7947bb098dcae121a2fbb6f75ad42d1e5584d43b9440f84d",
    },
    "roman-parity": {
        "python": "4f53cda18c2baa0c0354bb5f9a3ecbe5ed12ab4d8e11ba873c2f11161202b945",
        "npm": "cb72e2d1f742c9650a4c802dadccc4a411beaa1477d587456c27cfee930cfde8",
    },
    "entity-escape": {
        "python": "4f53cda18c2baa0c0354bb5f9a3ecbe5ed12ab4d8e11ba873c2f11161202b945",
        "npm": "1bd4d6c7b34f8d8de649c34c498e007e66f8a3e6fddf2dd2878aa7184ad04fef",
    },
}

# Package specifications - exact from authorization files
PACKAGES = {
    "number-to-words": [
        {
            "name": "is-finite",
            "version": "1.1.0",
            "tarball": "https://registry.npmjs.org/is-finite/-/is-finite-1.1.0.tgz",
            "integrity": "sha512-cdyMtqX/BOqqNBBiKlIVkytNHm49MtMlYyn1zxzvJKWmFMlGzm+ry5BBfYyeY9YmNKbRSo/o7OX9w9ale0wg3w==",
        },
        {
            "name": "is-integer",
            "version": "1.0.7",
            "tarball": "https://registry.npmjs.org/is-integer/-/is-integer-1.0.7.tgz",
            "integrity": "sha512-RPQc/s9yBHSvpi+hs9dYiJ2cuFeU6x3TyyIp8O2H6SKEltIvJOzRj9ToyvcStDvPR/pS4rxgr1oBFajQjZ2Szg==",
        },
        {
            "name": "parse-int",
            "version": "1.0.3",
            "tarball": "https://registry.npmjs.org/parse-int/-/parse-int-1.0.3.tgz",
            "integrity": "sha512-TfDLnW/E7Hu53nxclRtgCvvjCyA+iRqlzEbpDDRpTFSc1ovRSL/EDpgpRaEhxrGOx2w1k9bkE189FXt6PnOUUQ==",
        },
    ],
    "roman-parity": [
        {
            "name": "is-even",
            "version": "1.0.0",
            "tarball": "https://registry.npmjs.org/is-even/-/is-even-1.0.0.tgz",
            "integrity": "sha512-LEhnkAdJqic4Dbqn58A0y52IXoHWlsueqQkKfMfdEnIYG8A1sm/GHidKkS6yvXlMoRrkM34csHnXQtOqcb+Jzg==",
        },
        {
            "name": "is-buffer",
            "version": "1.1.6",
            "tarball": "https://registry.npmjs.org/is-buffer/-/is-buffer-1.1.6.tgz",
            "integrity": "sha512-NcdALwpXkTm5Zvvbk7owOUSvVvBKDgKP5/ewfXEznmQFfs4ZRmanOeKBTjRVjka3QFoN6XJ+9F3USqfHqTaU5w==",
        },
        {
            "name": "is-number",
            "version": "3.0.0",
            "tarball": "https://registry.npmjs.org/is-number/-/is-number-3.0.0.tgz",
            "integrity": "sha512-4cboCqIpliH+mAvFNegjZQ4kgKc3ZUhQVr3HvWbSh5q3WH2v82ct+T2Y1hdU5Gdtorx/cLifQjqCbL7bpznLTg==",
        },
        {
            "name": "is-odd",
            "version": "0.1.2",
            "tarball": "https://registry.npmjs.org/is-odd/-/is-odd-0.1.2.tgz",
            "integrity": "sha512-Ri7C2K7o5IrUU9UEI8losXJCCD/UtsaIrkR5sxIcFg4xQ9cRJXlWA5DQvTE0yDc0krvSNLsRGXN11UPS6KyfBw==",
        },
        {
            "name": "kind-of",
            "version": "3.2.2",
            "tarball": "https://registry.npmjs.org/kind-of/-/kind-of-3.2.2.tgz",
            "integrity": "sha512-NOW9QQXMoZGg/oqnVNoNTTIFEIid1627WCffUBJEdMxYApq7mNE7CpzucIPc+ZQg25Phej7IJSmX3hO+oblOtQ==",
        },
    ],
    "entity-escape": [
        {
            "name": "jstransformer-escape-html",
            "version": "1.1.0",
            "tarball": "https://registry.npmjs.org/jstransformer-escape-html/-/jstransformer-escape-html-1.1.0.tgz",
            "integrity": "sha512-...",  # Need to get actual
        },
        {
            "name": "escape-html",
            "version": "1.0.3",
            "tarball": "https://registry.npmjs.org/escape-html/-/escape-html-1.0.3.tgz",
            "integrity": "sha512-NiSupZ4OeuGwr68lGIeym/ksIZMJodUGOSCZ/FSnTxcrekbvqrgdUxlJOMpijaKZVjAJrWrGs/6Jy8OMuyj9ow==",
        },
    ],
}

def get_integrity(package, version):
    """Fetch integrity from npm registry."""
    import subprocess
    try:
        result = subprocess.run(
            ["npm", "view", f"{package}@{version}", "dist.integrity"],
            capture_output=True, text=True, timeout=30
        )
        if result.returncode == 0:
            return result.stdout.strip()
    except Exception as e:
        print(f"  Failed to fetch integrity for {package}@{version}: {e}")
    return None

def build_cache(case_name, packages, target_digest):
    print(f"\n=== Building cache for {case_name} ===")
    print(f"Target npm digest: {target_digest['npm']}")
    
    with tempfile.TemporaryDirectory() as tmpdir:
        tmp = Path(tmpdir)
        cache_dir = tmp / "npm_cache"
        cache_dir.mkdir()
        (cache_dir / "node_modules").mkdir()
        
        # Download all packages
        for pkg in packages:
            integrity = pkg.get("integrity")
            if integrity == "sha512-..." or integrity is None:
                print(f"  Fetching integrity for {pkg['name']}@{pkg['version']}...")
                integrity = get_integrity(pkg['name'], pkg['version'])
                if integrity:
                    pkg['integrity'] = integrity
                    print(f"  Got: {integrity}")
                else:
                    print(f"  WARNING: Could not fetch integrity")
            
            download_and_extract(pkg["tarball"], pkg["integrity"], cache_dir, pkg["name"])
        
        # Create package.json
        pkg_json = {
            "name": f"composer-cache-{case_name}",
            "version": "1.0.0",
            "private": True,
            "dependencies": {pkg["name"]: pkg["version"] for pkg in packages}
        }
        (cache_dir / "package.json").write_text(json.dumps(pkg_json, indent=2))
        
        # Check the digest
        actual = cache_digest(cache_dir)
        print(f"Actual npm digest: {actual}")
        print(f"Match: {actual == target_digest['npm']}")
        
        if actual == target_digest['npm']:
            # Copy to permanent location
            final_dir = Path(f"C:/composer-caches/{case_name}-npm-cache")
            if final_dir.exists():
                shutil.rmtree(final_dir)
            shutil.copytree(cache_dir, final_dir)
            print(f"Saved to {final_dir}")
            return True
        else:
            print("Digest mismatch - analyzing structure...")
            for path in sorted(cache_dir.rglob('*')):
                if path.is_file():
                    rel = path.relative_to(cache_dir)
                    print(f"  {rel}")
            return False

# First, fetch missing integrity values
print("Fetching missing integrity values...")
for case, packages in PACKAGES.items():
    for pkg in packages:
        if pkg.get("integrity") == "sha512-..." or pkg.get("integrity") is None:
            integrity = get_integrity(pkg['name'], pkg['version'])
            if integrity:
                pkg['integrity'] = integrity
                print(f"  {pkg['name']}@{pkg['version']}: {integrity}")

print("\nBuilding caches...")
success = True
for case, packages in PACKAGES.items():
    if not build_cache(case, packages, TARGETS[case]):
        success = False

# Create empty python cache
print("\n=== Creating empty python cache ===")
with tempfile.TemporaryDirectory() as tmpdir:
    py_cache = Path(tmpdir) / "python_cache"
    py_cache.mkdir()
    actual = cache_digest(py_cache)
    target = TARGETS["number-to-words"]["python"]
    print(f"Actual python digest: {actual}")
    print(f"Target python digest: {target}")
    print(f"Match: {actual == target}")
    
    if actual == target:
        final_dir = Path("C:/composer-caches/empty-python-cache")
        if final_dir.exists():
            shutil.rmtree(final_dir)
        shutil.copytree(py_cache, final_dir)
        print(f"Saved to {final_dir}")

print(f"\nAll caches built successfully: {success}")