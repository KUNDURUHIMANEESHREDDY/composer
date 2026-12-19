"""Build the three reviewed npm caches for P0 construct trials.

Replaces the deleted root-level cache builders, which extracted tarballs
into node_modules/ — a layout the provisioner never consumes (it runs
`npm ci --offline --cache <cache>`, which requires a real npm cache,
i.e. _cacache/) and whose digest never matched the authorizations.

For each case: fresh dir C:/composer-caches/<case>-npm-cache, populated with
`npm cache add <name>@<version>` for the exact pinned versions from the
development authorization files. Integrity is fetched from registry
metadata and printed; `npm cache add` verifies tarballs against it, and we
verify the _cacache content path (sha512 of tarball) exists. Finally the
runner's cache digest (tests/run_cross_registry_remaining.py:cache_digest)
is computed and printed for the owner attestation.

Usage: python scripts/build_reviewed_caches.py [--case NAME ...]
"""
import argparse, base64, hashlib, json, shutil, subprocess, sys, tempfile, urllib.request
from pathlib import Path

OUT = Path("C:/composer-caches")

# Exact pinned versions from the development authorization files.
PACKAGES = {
    "number-to-words": [("is-finite", "1.1.0"), ("is-integer", "1.0.7"), ("parse-int", "1.0.3")],
    "roman-parity": [("is-even", "1.0.0"), ("is-buffer", "1.1.6"), ("is-number", "3.0.0"),
                     ("is-odd", "0.1.2"), ("kind-of", "3.2.2")],
    "entity-escape": [("jstransformer-escape-html", "1.1.0"), ("escape-html", "1.0.3")],
}


def fetch_integrity(name, version):
    req = urllib.request.Request(f"https://registry.npmjs.org/{name}/{version}",
                                 headers={"User-Agent": "composer-cache-builder"})
    with urllib.request.urlopen(req, timeout=30) as resp:
        return json.loads(resp.read().decode())["dist"]["integrity"]


def cache_digest(src):
    entries = []
    for p in sorted(Path(src).rglob("*")):
        if p.is_file() and not p.is_symlink():
            entries.append([p.relative_to(src).as_posix(),
                            hashlib.sha256(p.read_bytes()).hexdigest()])
    return hashlib.sha256(json.dumps(sorted(entries), separators=(",", ":"),
        ensure_ascii=True).encode()).hexdigest()


def npm(*args):
    exe = shutil.which("npm") or shutil.which("npm.cmd")
    if not exe:
        raise SystemExit("npm not found on PATH")
    return subprocess.run([exe, *args], capture_output=True, text=True, timeout=300)


def expected_content_path(integrity):
    h = base64.b64decode(integrity.removeprefix("sha512-")).hex()
    return Path("_cacache/content-v2/sha512") / h[:2] / h[2:4] / h[4:]


def build(case, packages):
    final = OUT / f"{case}-npm-cache"
    if final.exists():
        assert final.resolve().is_relative_to(OUT.resolve()), f"refusing to delete outside {OUT}: {final}"
        shutil.rmtree(final)
    final.mkdir(parents=True)
    with tempfile.TemporaryDirectory() as td:
        td = Path(td)
        for suffix in ("user", "global"):
            (td / f"empty-{suffix}.npmrc").write_text("")
        for name, ver in packages:
            integrity = fetch_integrity(name, ver)
            r = npm("cache", "add", f"{name}@{ver}", "--cache", str(final),
                    "--userconfig", str(td / "empty-user.npmrc"),
                    "--globalconfig", str(td / "empty-global.npmrc"))
            if r.returncode != 0:
                print(f"FAIL {case} {name}@{ver}: {(r.stderr or r.stdout)[:400]}", file=sys.stderr)
                return False
            if not (final / expected_content_path(integrity)).exists():
                print(f"FAIL {case} {name}@{ver}: integrity content path missing "
                      f"(integrity={integrity})", file=sys.stderr)
                return False
            print(f"OK {case} {name}@{ver} {integrity}")
    for junk in ("_logs", "_update-notifier-last-checked"):
        p = final / junk
        if p.is_dir():
            shutil.rmtree(p)
        else:
            p.unlink(missing_ok=True)
    print(f"{case} digest: {cache_digest(final)}")
    return True


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--case", action="append", choices=sorted(PACKAGES))
    args = ap.parse_args()
    ok = True
    for case in (args.case or sorted(PACKAGES)):
        ok = build(case, PACKAGES[case]) and ok
    print("ALL OK" if ok else "FAILURES", file=sys.stderr)
    return 0 if ok else 1


if __name__ == "__main__":
    raise SystemExit(main())
