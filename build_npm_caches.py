import json, hashlib, subprocess, tempfile, shutil, os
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

def run(cmd, cwd=None):
    result = subprocess.run(cmd, cwd=cwd, capture_output=True, text=True, shell=True)
    if result.returncode != 0:
        print(f"Command failed: {cmd}")
        print(f"stdout: {result.stdout}")
        print(f"stderr: {result.stderr}")
        raise Exception(f"Command failed with exit code {result.returncode}")
    return result

# Target digests
TARGETS = {
    "number-to-words": "2dca91d487e3dc1c7947bb098dcae121a2fbb6f75ad42d1e5584d43b9440f84d",
    "roman-parity": "cb72e2d1f742c9650a4c802dadccc4a411beaa1477d587456c27cfee930cfde8",
    "entity-escape": "1bd4d6c7b34f8d8de649c34c498e007e66f8a3e6fddf2dd2878aa7184ad04fef",
}

# Package specifications from the authorization files
PACKAGES = {
    "number-to-words": [
        ("is-finite", "1.1.0"),
        ("is-integer", "1.0.7"),
    ],
    "roman-parity": [
        ("is-even", "1.0.0"),  # from root_npm
        ("is-buffer", "1.1.6"),  # from npm_dependencies
    ],
    "entity-escape": [
        ("jstransformer-escape-html", "1.1.0"),
        ("escape-html", "1.0.3"),
    ],
}

def build_cache(case_name, packages, target_digest):
    print(f"\n=== Building cache for {case_name} ===")
    print(f"Target digest: {target_digest}")
    
    with tempfile.TemporaryDirectory() as tmpdir:
        tmp = Path(tmpdir)
        cache_dir = tmp / "npm_cache"
        cache_dir.mkdir()
        
        # Create package.json for npm install
        pkg_json = {
            "name": f"composer-cache-{case_name}",
            "version": "1.0.0",
            "private": True,
            "dependencies": {name: f"^{version}" for name, version in packages}
        }
        (cache_dir / "package.json").write_text(json.dumps(pkg_json, indent=2))
        
        # Run npm install with exact versions
        print("Installing packages...")
        for name, version in packages:
            run(f"npm install {name}@{version} --ignore-scripts --prefer-offline", cwd=cache_dir)
        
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
            print("Digest mismatch - need different approach")

for case, packages in PACKAGES.items():
    build_cache(case, packages, TARGETS[case])