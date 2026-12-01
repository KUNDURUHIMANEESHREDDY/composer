"""Reviewed, offline native package resolution preflight for Composer.

Uses existing package managers, not a second solver. No application checkout,
build script, source distribution, lifecycle script, or installation is run.
Inputs are explicit reviewed local caches; output is an advisory resolution
report, not supply-chain approval or behavioral integration evidence.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
import zipfile
from email.parser import BytesParser
from urllib.parse import urlsplit
from urllib.request import url2pathname

LIMIT = 8 * 1024 * 1024
NAME = r"[A-Za-z0-9][A-Za-z0-9_.-]{0,127}"
PY_REQ = re.compile(NAME + r"(?:\s*(?:==|!=|>=|<=|~=|>|<)\s*[A-Za-z0-9.*+!-]+(?:\s*,\s*(?:==|!=|>=|<=|~=|>|<)\s*[A-Za-z0-9.*+!-]+)*)?")
NPM_NAME = re.compile(r"(?:@[a-z0-9][a-z0-9._-]*/)?[a-z0-9][a-z0-9._-]{0,127}")
NPM_VERSION = re.compile(r"[~^]?\d+\.\d+\.\d+(?:-[A-Za-z0-9.-]+)?")
GO_NAME = re.compile(r"[a-z0-9][a-z0-9.-]*(?:/[A-Za-z0-9][A-Za-z0-9_.-]*)+")
GO_VERSION = re.compile(r"v\d+\.\d+\.\d+(?:[-+][A-Za-z0-9.+-]+)?")
PC_REQ = re.compile(NAME + r"(?:\s*(?:>=|<=|=|>|<)\s*[A-Za-z0-9._+-]+)?")
MAX_PACKAGES = 4096


def require(condition, message):
    if not condition:
        raise ValueError(message)


def read_json(path):
    require(path.is_file() and not path.is_symlink() and path.stat().st_size <= LIMIT,
            "missing, unsafe or oversized JSON file")
    return json.loads(path.read_text(encoding="utf-8"))


def digest(path):
    with path.open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def validate(ecosystem, requirements):
    require(isinstance(requirements, dict) and 1 <= len(requirements) <= 64,
            "provide 1-64 explicit dependency constraints")
    for name, version in requirements.items():
        require(isinstance(name, str) and isinstance(version, str) and len(version) <= 128,
                "dependency names and constraints must be bounded strings")
        if ecosystem == "python":
            valid = (re.fullmatch(NAME, name) and (not version or version.lstrip().startswith(("=", "!", "<", ">", "~")))
                     and PY_REQ.fullmatch(name + version))
        elif ecosystem == "npm":
            valid = NPM_NAME.fullmatch(name) and NPM_VERSION.fullmatch(version)
        elif ecosystem == "go":
            valid = GO_NAME.fullmatch(name) and GO_VERSION.fullmatch(version)
        elif ecosystem == "cpp":
            valid = re.fullmatch(NAME, name) and PC_REQ.fullmatch(name + " " + version if version else name)
        else:
            valid = False
        require(valid, f"unsupported dependency constraint for {ecosystem}: {name!r}")


def isolated_env(root):
    # Do not pass registry credentials, package manager configuration, or
    # developer project settings to native tools.
    env = {key: os.environ[key] for key in ("PATH", "SYSTEMROOT", "WINDIR", "COMSPEC", "PATHEXT")
           if key in os.environ}
    home = root / "home"
    home.mkdir()
    env.update(HOME=str(home), USERPROFILE=str(home), APPDATA=str(home),
               LOCALAPPDATA=str(home), TEMP=str(root), TMP=str(root), TMPDIR=str(root),
               CI="true", NO_COLOR="1", GIT_ALLOW_PROTOCOL="", GIT_TERMINAL_PROMPT="0")
    return env


def run(args, root, env):
    tool = shutil.which(args[0])
    require(tool is not None, f"native tool unavailable: {args[0]}")
    proc = subprocess.run([tool, *args[1:]], cwd=root, env=env, capture_output=True,
                          timeout=120, encoding="utf-8", errors="replace")
    require(len(proc.stdout) <= LIMIT and len(proc.stderr) <= LIMIT, "native output exceeded limit")
    if proc.returncode:
        raise RuntimeError(f"{args[0]} rejected resolution: {proc.stderr[-1800:]}")
    return proc.stdout.strip()


def inspect_wheelhouse(cache):
    # pip --no-index still accepts direct-URL requirements from wheel metadata.
    # Refuse them before invoking the resolver, and admit wheel files only.
    entries = list(cache.iterdir())
    require(0 < len(entries) <= MAX_PACKAGES, "wheelhouse outside bounded inventory")
    for wheel in entries:
        require(wheel.is_file() and not wheel.is_symlink() and wheel.suffix == ".whl",
                "wheelhouse must contain only regular reviewed wheel files")
        with zipfile.ZipFile(wheel) as archive:
            metadata = [i for i in archive.infolist() if i.filename.endswith(".dist-info/METADATA")]
            require(len(metadata) == 1 and metadata[0].file_size <= 1024 * 1024,
                    "invalid or oversized wheel metadata")
            parsed = BytesParser().parsebytes(archive.read(metadata[0]))
            for dependency in parsed.get_all("Requires-Dist", []):
                require("@" not in dependency and "://" not in dependency,
                        "direct URL dependency in wheel metadata refused")


def python_resolve(req, cache, root, env):
    inspect_wheelhouse(cache)
    env.update(PIP_CONFIG_FILE=os.devnull, PIP_DISABLE_PIP_VERSION_CHECK="1")
    report = root / "report.json"
    run([sys.executable, "-I", "-m", "pip", "--isolated", "install", "--dry-run",
         "--ignore-installed", "--no-index", "--only-binary=:all:", "--no-cache-dir",
         "--find-links", str(cache), "--report", str(report), *[n + v for n, v in req.items()]],
        root, env)
    packages = []
    for row in read_json(report)["install"]:
        info = row["download_info"]
        url = urlsplit(info["url"])
        require(url.scheme == "file" and not url.netloc, "wheel must be a local file")
        wheel = Path(url2pathname(url.path)).resolve()
        require(wheel.is_relative_to(cache) and wheel.suffix == ".whl" and wheel.is_file(),
                "resolved wheel outside reviewed wheelhouse")
        sha = info.get("archive_info", {}).get("hashes", {}).get("sha256")
        require(isinstance(sha, str) and sha == digest(wheel), "wheel digest mismatch")
        packages.append({"name": row["metadata"]["name"], "version": row["metadata"]["version"],
                         "sha256": sha, "requested": row.get("requested", False),
                         "requires": row["metadata"].get("requires_dist", [])})
    return packages, {"wheel_only": True, "target": "native Python interpreter",
                      "native_report_sha256": digest(report)}


def npm_resolve(req, cache, root, env):
    manifest = {"name": "composer-resolution", "version": "0.0.0", "private": True,
                "dependencies": req}
    (root / "package.json").write_text(json.dumps(manifest), encoding="utf-8")
    # Offline npm can write cache bookkeeping. Caller supplies a disposable
    # cache, never a project checkout or a private shared cache.
    env.update(NPM_CONFIG_USERCONFIG=str(root / "home" / "empty-user.npmrc"),
               NPM_CONFIG_GLOBALCONFIG=str(root / "home" / "empty-global.npmrc"))
    run(["npm", "install", "--offline", "--package-lock-only", "--ignore-scripts",
         "--no-audit", "--no-fund", "--registry=https://registry.npmjs.org/",
         "--cache", str(cache)], root, env)
    lock = root / "package-lock.json"
    packages = []
    for path, row in read_json(lock)["packages"].items():
        if not path:
            continue
        require(path.startswith("node_modules/") and ".." not in path.split("/"),
                "unexpected npm lock path")
        resolved = urlsplit(row.get("resolved", ""))
        require(resolved.scheme == "https" and resolved.netloc == "registry.npmjs.org",
                "non-public npm registry dependency refused")
        require(isinstance(row.get("integrity"), str) and
                re.fullmatch(r"sha(?:512|384|256|1)-[A-Za-z0-9+/=]+", row["integrity"]),
                "registry lock integrity missing")
        packages.append({"path": path, "version": row["version"],
                         "integrity": row["integrity"], "requires": row.get("dependencies", {}),
                         "optional": row.get("optional", False)})
    require(not (root / "node_modules").exists(), "unexpected npm installation")
    return packages, {"lock_sha256": digest(lock), "lock": read_json(lock),
                      "lifecycle_scripts_disabled": True, "archive_bytes_verified": False}


def json_stream(text):
    decoder = json.JSONDecoder()
    while text.strip():
        text = text.lstrip()
        obj, pos = decoder.raw_decode(text)
        yield obj
        text = text[pos:]


def go_resolve(req, cache, root, env):
    version = run(["go", "version"], root, env)
    minor = re.search(r"\bgo(\d+\.\d+)", version)
    require(minor is not None, "unsupported Go version")
    env.update(GOPROXY=cache.as_uri(), GOSUMDB="off", GONOPROXY="none", GONOSUMDB="none",
               GOPRIVATE="", GOINSECURE="", GOTOOLCHAIN="local", GOWORK="off",
               GOENV="off", GOVCS="*:off", GOPATH=str(root / "gopath"),
               GOMODCACHE=str(root / "modcache"))
    (root / "go.mod").write_text("module composer.invalid/resolution\n\ngo " + minor[1] +
        "\n\nrequire (\n" + "".join(f"\t{n} {v}\n" for n, v in req.items()) + ")\n",
        encoding="utf-8")
    run(["go", "mod", "download", "all"], root, env)
    graph = run(["go", "mod", "graph"], root, env)
    modules = list(json_stream(run(["go", "list", "-m", "-json", "all"], root, env)))
    packages = []
    for row in modules:
        if row.get("Main"):
            continue
        require(not row.get("Replace") and not row.get("Error"), "unresolved or replaced Go module")
        packages.append({"name": row["Path"], "version": row["Version"],
                         "sum": row.get("Sum"), "go_mod_sum": row.get("GoModSum")})
    require(all(row["sum"] and row["go_mod_sum"] for row in packages),
            "Go module checksum evidence missing")
    return packages, {"graph": graph.splitlines(), "go_sum_sha256": digest(root / "go.sum"),
                      "go_sum": (root / "go.sum").read_text(encoding="utf-8"),
                      "sumdb_online_verified": False, "trusted_local_proxy_only": True}


def cpp_resolve(req, cache, root, env):
    # pkg-config resolves installed native metadata; this does not fetch or
    # solve alternative package versions, build recipes, or install binaries.
    env.update(PKG_CONFIG_PATH="", PKG_CONFIG_LIBDIR=str(cache))
    pending = [n + (" " + v if v else "") for n, v in req.items()]
    packages = {}
    checked = set()
    while pending:
        constraint = pending.pop(0).strip()
        require(PC_REQ.fullmatch(constraint), "unsupported pkg-config dependency expression")
        if constraint in checked:
            continue
        checked.add(constraint)
        require(len(checked) <= MAX_PACKAGES, "native dependency bound exceeded")
        run(["pkg-config", "--exists", constraint], root, env)
        name = re.match(NAME, constraint)[0]
        if name in packages:
            continue
        public = run(["pkg-config", "--print-requires", name], root, env).splitlines()
        private = run(["pkg-config", "--print-requires-private", name], root, env).splitlines()
        packages[name] = {"name": name, "version": run(["pkg-config", "--modversion", name], root, env),
                          "requires": public, "requires_private": private}
        pending.extend(public + private)
    return list(packages.values()), {"installed_metadata_only": True,
                                    "package_install_or_version_selection": False}


RESOLVERS = {"python": python_resolve, "npm": npm_resolve, "go": go_resolve, "cpp": cpp_resolve}


def resolve(ecosystem, requirements, cache):
    validate(ecosystem, requirements)
    require(cache.is_dir() and not cache.is_symlink(), "reviewed local cache directory required")
    cache = cache.resolve()
    with tempfile.TemporaryDirectory(prefix="composer-native-resolution-") as temp:
        root = Path(temp)
        packages, evidence = RESOLVERS[ecosystem](requirements, cache, root, isolated_env(root))
    require(0 < len(packages) <= MAX_PACKAGES, "missing or oversized native package closure")
    return {"schema_version": 1, "ecosystem": ecosystem, "requirements": requirements,
            "packages": packages, "package_count": len(packages), "evidence": evidence,
            "resolution_only": True, "behavior_verified": False, "production_ready": False,
            "os_network_isolation_verified": False}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("ecosystem", choices=RESOLVERS)
    parser.add_argument("requirements", type=Path, help="JSON object of reviewed package constraints")
    parser.add_argument("--cache", type=Path, required=True)
    parser.add_argument("--reviewed-local-cache", action="store_true", required=True)
    args = parser.parse_args()
    try:
        report = resolve(args.ecosystem, read_json(args.requirements), args.cache)
        print(json.dumps(report, indent=2, sort_keys=True))
        return 0
    except (ValueError, RuntimeError, OSError, KeyError, zipfile.BadZipFile, subprocess.TimeoutExpired) as exc:
        print(f"dependency resolution refused: {exc}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
