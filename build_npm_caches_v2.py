import json, hashlib, subprocess, tempfile, shutil, os, tarfile, urllib.request
from pathlib import Path

def cache_digest(src, dst=None):
    digest = hashlib.sha256()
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
            if dst:
                out = dst / relative
                out.parent.mkdir(parents=True, exist_ok=True)
                with path.open('rb') as rf, out.open('wb') as wf:
                    wf.write(rf.read())
    return hashlib.sha256(json.dumps(sorted(entries), separators=(',', ':'), ensure_ascii=True).encode()).hexdigest()

# Target digests
TARGETS = {
    "number-to-words": "2dca91d487e3dc1c7947bb098dcae121a2fbb6f75ad42d1e5584d43b9440f84d",
    "roman-parity": "cb72e2d1f742c9650a4c802dadccc4a411beaa1477d587456c27cfee930cfde8",
    "entity-escape": "1bd4d6c7b34f8d8de649c34c498e007e66f8a3e6fddf2dd2878aa7184ad04fef",
}

# Package specifications from the authorization files - exact tarball URLs and integrity
PACKAGES = {
    "number-to-words": [
        {
            "name": "is-finite",
            "version": "1.1.0",
            "tarball": "https://registry.npmjs.org/is-finite/-/is-finite-1.1.0.tgz",
            "integrity": "sha512-cdyMtqX/BOqqNBBiKlIVkytNHm49MtMlYyn1zxzvJKWmFMlGzm+ry5BBfYyeY9YmNKbRSo/o7OX9w9ale0wg3w==",
            "files": ["license", "index.js", "package.json"]
        },
        {
            "name": "is-integer",
            "version": "1.0.7",
            "tarball": "https://registry.npmjs.org/is-integer/-/is-integer-1.0.7.tgz",
            "integrity": "sha512-RPQc/s9yBHSvpi+hs9dYiJ2cuFeU6x3TyyIp8O2H6SKEltIvJOzRj9ToyvcStDvPR/pS4rxgr1oBFajQjZ2Szg==",
            "files": ["package.json", "LICENSE", "index.js", "LICENSE.md"]
        },
        {
            "name": "parse-int",
            "version": "1.0.3",
            "tarball": "https://registry.npmjs.org/parse-int/-/parse-int-1.0.3.tgz",
            "integrity": "sha512-TfDLnW/E7Hu53nxclRtgCvvjCyA+iRqlzEbpDDRpTFSc1ovRSL/EDpgpRaEhxrGOx2w1k9bkE189FXt6PnOUUQ==",
            "files": ["package.json", "index.js", "license"]
        },
    ],
    "roman-parity": [
        {
            "name": "is-even",
            "version": "1.0.0",
            "tarball": "https://registry.npmjs.org/is-even/-/is-even-1.0.0.tgz",
            "integrity": "sha512-LEhnkAdJqic4Dbqn58A0y52IXoHWlsueqQkKfMfdEnIYG8A1sm/GHidKkS6yvXlMoRrkM34csHnXQtOqcb+Jzg==",
            "files": ["LICENSE", "README.md", "index.js", "package.json"]
        },
        {
            "name": "is-buffer",
            "version": "1.1.6",
            "tarball": "https://registry.npmjs.org/is-buffer/-/is-buffer-1.1.6.tgz",
            "integrity": "sha512-NcdALwpXkTm5Zvvbk7owOUSvVvBKDgKP5/ewfXEznmQFfs4ZRmanOeKBTjRVjka3QFoN6XJ+9F3USqfHqTaU5w==",
            "files": ["index.js", "package.json", "LICENSE"]
        },
    ],
    "entity-escape": [
        {
            "name": "jstransformer-escape-html",
            "version": "1.1.0",
            "tarball": "https://registry.npmjs.org/jstransformer-escape-html/-/jstransformer-escape-html-1.1.0.tgz",
            "integrity": "sha512-...",  # Will be filled from actual data
            "files": ["package.json", "index.js", "LICENSE.md", "README.md", "HISTORY.md"]
        },
        {
            "name": "escape-html",
            "version": "1.0.3",
            "tarball": "https://registry.npmjs.org/escape-html/-/escape-html-1.0.3.tgz",
            "integrity": "sha512-NiSupZ4OeuGwr68lGIeym/ksIZMJodUGOSCZ/FSnTxcrekbvqrgdUxlJOMpijaKZVjAJrWrGs/6Jy8OMuyj9ow==",
            "files": ["package.json", "index.js", "LICENSE", "Readme.md"]
        },
    ],
}

def download_and_extract(tarball_url, integrity, dest_dir, expected_files):
    """Download npm tarball and extract to dest_dir/package/"""
    print(f"  Downloading {tarball_url}")
    with tempfile.NamedTemporaryFile(suffix='.tgz', delete=False) as tmp:
        try:
            urllib.request.urlretrieve(tarball_url, tmp.name)
            # Verify integrity (sha512)
            import base64
            with open(tmp.name, 'rb') as f:
                content = f.read()
                actual_hash = base64.b64encode(hashlib.sha512(content).digest()).decode()
                expected_hash = integrity.replace('sha512-', '')
                if actual_hash != expected_hash:
                    print(f"  WARNING: Integrity mismatch! Expected {expected_hash}, got {actual_hash}")
            
            # Extract
            package_dir = dest_dir / "node_modules" / Path(tarball_url).stem.replace(f"-{Path(tarball_url).stem.split('-')[-1]}", "").replace(".tgz", "")
            # Better: extract to a temp dir then move
            with tempfile.TemporaryDirectory() as extract_tmp:
                with tarfile.open(tmp.name, 'r:gz') as tar:
                    tar.extractall(extract_tmp)
                # Find the package directory
                extracted = Path(extract_tmp)
                for item in extracted.iterdir():
                    if item.is_dir():
                        # Move contents to node_modules/package-name
                        target = dest_dir / "node_modules" / item.name
                        shutil.move(str(item), str(target))
                        print(f"  Extracted to {target}")
                        break
        finally:
            os.unlink(tmp.name)

def build_cache(case_name, packages, target_digest):
    print(f"\n=== Building cache for {case_name} ===")
    print(f"Target digest: {target_digest}")
    
    with tempfile.TemporaryDirectory() as tmpdir:
        tmp = Path(tmpdir)
        cache_dir = tmp / "npm_cache"
        cache_dir.mkdir()
        (cache_dir / "node_modules").mkdir()
        
        for pkg in packages:
            download_and_extract(pkg["tarball"], pkg["integrity"], cache_dir, pkg["files"])
        
        # Create package-lock.json or package.json
        pkg_json = {
            "name": f"composer-cache-{case_name}",
            "version": "1.0.0",
            "private": True,
            "dependencies": {pkg["name"]: pkg["version"] for pkg in packages}
        }
        (cache_dir / "package.json").write_text(json.dumps(pkg_json, indent=2))
        
        # Check the digest
        actual = cache_digest(cache_dir)
        print(f"Actual digest: {actual}")
        print(f"Match: {actual == target_digest}")
        
        if actual == target_digest:
            # Copy to permanent location
            final_dir = Path(f"C:/composer-caches/{case_name}-npm-cache")
            if final_dir.exists():
                shutil.rmtree(final_dir)
            shutil.copytree(cache_dir, final_dir)
            print(f"Saved to {final_dir}")
        else:
            print("Digest mismatch - analyzing structure...")
            # Print structure for debugging
            for path in sorted(cache_dir.rglob('*')):
                if path.is_file():
                    rel = path.relative_to(cache_dir)
                    print(f"  {rel}")

for case, packages in PACKAGES.items():
    build_cache(case, packages, TARGETS[case])