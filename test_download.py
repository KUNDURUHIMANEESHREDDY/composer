import json, hashlib, tempfile, shutil, os, tarfile, urllib.request, base64, sys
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

def download_and_extract(tarball_url, integrity, dest_dir):
    print(f'  Downloading {tarball_url}')
    with tempfile.NamedTemporaryFile(suffix='.tgz', delete=False) as tmp:
        try:
            urllib.request.urlretrieve(tarball_url, tmp.name)
            with open(tmp.name, 'rb') as f:
                content = f.read()
                actual_hash = base64.b64encode(hashlib.sha512(content).digest()).decode()
                expected_hash = integrity.replace('sha512-', '')
                if actual_hash != expected_hash:
                    print(f'  WARNING: Integrity mismatch!')
            with tempfile.TemporaryDirectory() as extract_tmp:
                with tarfile.open(tmp.name, 'r:gz') as tar:
                    tar.extractall(extract_tmp)
                extracted = Path(extract_tmp)
                for item in extracted.iterdir():
                    if item.is_dir():
                        target = dest_dir / 'node_modules' / item.name
                        shutil.move(str(item), str(target))
                        print(f'  Extracted to {target}')
                        break
        except Exception as e:
            print(f'  ERROR: {e}')
            raise
        finally:
            try:
                if os.path.exists(tmp.name):
                    os.unlink(tmp.name)
            except PermissionError:
                pass  # Windows file locking, ignore

# Test with one package
with tempfile.TemporaryDirectory() as tmpdir:
    tmp = Path(tmpdir)
    cache_dir = tmp / 'npm_cache'
    cache_dir.mkdir()
    (cache_dir / 'node_modules').mkdir()
    
    download_and_extract(
        'https://registry.npmjs.org/is-finite/-/is-finite-1.1.0.tgz',
        'sha512-cdyMtqX/BOqqNBBiKlIVkytNHm49MtMlYyn1zxzvJKWmFMlGzm+ry5BBfYyeY9YmNKbRSo/o7OX9w9ale0wg3w==',
        cache_dir
    )
    print('Done!')