import json, hashlib
from pathlib import Path
import tempfile

def cache_digest(src, dst=None):
    digest = hashlib.sha256()
    entries = []
    src = Path(src)
    for path in sorted(src.rglob('*')):
        if path.is_file() and not path.is_symlink():
            relative = path.relative_to(src)
            with path.open('rb') as f:
                size = path.stat().st_size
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

# Create empty python cache
tmp = Path(tempfile.mkdtemp(prefix='test-py-cache-'))
print('Empty python cache digest:', cache_digest(tmp))

# Create npm cache with some structure
tmp2 = Path(tempfile.mkdtemp(prefix='test-npm-cache-'))
(tmp2 / 'node_modules').mkdir()
(tmp2 / 'node_modules' / 'package.json').write_text('{}')
print('Empty npm cache digest:', cache_digest(tmp2))