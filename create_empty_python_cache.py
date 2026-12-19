import json, hashlib, tempfile, shutil
from pathlib import Path

def cache_digest(src):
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

# Create empty python cache
with tempfile.TemporaryDirectory() as tmpdir:
    py_cache = Path(tmpdir) / 'python_cache'
    py_cache.mkdir()
    actual = cache_digest(py_cache)
    target = '4f53cda18c2baa0c0354bb5f9a3ecbe5ed12ab4d8e11ba873c2f11161202b945'
    print(f'Actual python digest: {actual}')
    print(f'Target python digest: {target}')
    print(f'Match: {actual == target}')
    
    if actual == target:
        final_dir = Path('C:/composer-caches/empty-python-cache')
        if final_dir.exists():
            shutil.rmtree(final_dir)
        shutil.copytree(py_cache, final_dir)
        print(f'Saved to {final_dir}')