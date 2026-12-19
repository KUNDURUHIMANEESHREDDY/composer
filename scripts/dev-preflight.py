#!/usr/bin/env python3
"""Stdlib-only preflight for Composer P0 construct mode.

Reports OK/MISSING/FAIL per check (one line each, with a fix hint on
non-OK lines) and exits nonzero if any required check fails.
Every subprocess/network call has a timeout; nothing here runs
cargo fmt/build or modifies the repo.
"""

import hashlib
import json
import re
import shutil
import subprocess
import sys
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
MIN_RUSTC = (1, 90, 0)
OLLAMA_URL = "http://127.0.0.1:11434/api/tags"
OLLAMA_MODEL = "qwen2.5:3b-instruct"
EXPECTED_CASES = ["number-to-words", "roman-parity", "entity-escape"]

_failures = []


def report(status, label, detail, fix="", required=True):
    line = f"[{status}] {label}: {detail}"
    if status != "OK" and fix:
        line += f" | Fix: {fix}"
    print(line, flush=True)
    if required and status != "OK":
        _failures.append(label)


def run(args, timeout):
    """Return (returncode|None, combined output). Never raises/hangs."""
    try:
        proc = subprocess.run(
            args,
            capture_output=True,
            text=True,
            encoding="utf-8",
            errors="replace",
            timeout=timeout,
            check=False,
        )
        return proc.returncode, (proc.stdout or "") + (proc.stderr or "")
    except subprocess.TimeoutExpired:
        return None, f"timed out after {timeout}s"
    except OSError as exc:
        return None, " ".join(str(exc).split())


def first_line(text):
    for line in text.splitlines():
        if line.strip():
            return line.strip()
    return ""


def extract_construct_command():
    """First bash block in RUN_CONSTRUCT_MODE.md running all 3 cases, or None."""
    doc = ROOT / "RUN_CONSTRUCT_MODE.md"
    try:
        text = doc.read_text(encoding="utf-8")
    except OSError:
        return None
    for block in re.findall(r"```[^\n]*\n(.*?)```", text, re.S):
        if "run_cross_registry_remaining.py" in block and all(
            f"--case {case}" in block for case in EXPECTED_CASES
        ):
            return block.strip()
    return None


def main():
    print(f"Composer dev preflight (repo: {ROOT})", flush=True)

    # 1. cargo + rustc present, rustc >= 1.90
    cargo = shutil.which("cargo")
    rustc = shutil.which("rustc")
    if not cargo or not rustc:
        missing = [n for n, p in (("cargo", cargo), ("rustc", rustc)) if not p]
        report(
            "MISSING", "1 cargo/rustc",
            f"not found: {', '.join(missing)}",
            "Install Rust via https://rustup.rs, then reopen the terminal.",
        )
    else:
        rc, out = run([rustc, "--version"], timeout=5)
        match = re.search(r"(\d+)\.(\d+)\.(\d+)", out) if rc == 0 else None
        if match is None:
            report(
                "FAIL", "1 cargo/rustc",
                f"rustc --version failed (rc={rc}): {first_line(out)}",
                "Reinstall/repair Rust via https://rustup.rs.",
            )
        else:
            version = tuple(int(p) for p in match.groups())
            if version < MIN_RUSTC:
                report(
                    "FAIL", "1 cargo/rustc",
                    f"rustc {'.'.join(map(str, version))} < 1.90.0 (cargo: {cargo})",
                    "Run: rustup update stable",
                )
            else:
                report(
                    "OK", "1 cargo/rustc",
                    f"rustc {'.'.join(map(str, version))} >= 1.90 ({rustc}); cargo ({cargo})",
                )

    # 2. cargo fmt --check deliberately skipped (slow/blocking); cargo presence only.
    if cargo:
        report(
            "OK", "2 cargo fmt",
            "skipped by design (cargo present); check manually with: cargo fmt --all -- --check",
            required=False,
        )
    else:
        report(
            "MISSING", "2 cargo fmt",
            "skipped (no cargo); fmt check not run",
            "Install Rust via https://rustup.rs.",
            required=False,
        )

    # 3. git present
    git = shutil.which("git")
    if git:
        report("OK", "3 git", f"found ({git})")
    else:
        report(
            "MISSING", "3 git", "not found on PATH",
            "Install Git for Windows from https://git-scm.com/download/win.",
        )

    # 4. Docker CLI present and daemon reachable (quick docker info)
    docker = shutil.which("docker")
    if not docker:
        report(
            "MISSING", "4 docker",
            "docker CLI not found on PATH",
            "Install Docker Desktop from https://www.docker.com/products/docker-desktop.",
        )
    else:
        rc, out = run([docker, "info", "--format", "{{.ServerVersion}}"], timeout=8)
        if rc == 0 and first_line(out):
            report("OK", "4 docker", f"daemon reachable, server {first_line(out)} ({docker})")
        else:
            report(
                "FAIL", "4 docker",
                f"docker info failed (rc={rc}): {first_line(out) or 'no output'}",
                "Start Docker Desktop and wait until the daemon is running.",
            )

    # 5. Ollama reachable (3s) with qwen2.5:3b-instruct listed
    try:
        with urllib.request.urlopen(OLLAMA_URL, timeout=3) as resp:
            payload = json.loads(resp.read().decode("utf-8", "replace"))
        names = [
            m.get("name", "") for m in payload.get("models", []) if isinstance(m, dict)
        ] if isinstance(payload, dict) else []
    except Exception as exc:  # URLError/timeout/bad JSON: report, never hang/crash
        report(
            "FAIL", "5 ollama",
            f"unreachable at {OLLAMA_URL}: {' '.join(str(exc).split())}",
            "Start Ollama (ollama serve) and pull the model: ollama pull qwen2.5:3b-instruct",
        )
    else:
        if OLLAMA_MODEL in names:
            report("OK", "5 ollama", f"reachable; model {OLLAMA_MODEL} listed ({len(names)} model(s))")
        else:
            report(
                "FAIL", "5 ollama",
                f"reachable but {OLLAMA_MODEL} not listed (found: {', '.join(names) or 'none'})",
                f"Run: ollama pull {OLLAMA_MODEL}",
            )

    # 6. Built discovered-graph binary exists
    exe = ROOT / "target" / "debug" / "composer-discovered-graph.exe"
    if exe.is_file():
        report("OK", "6 composer-discovered-graph.exe", f"exists ({exe})")
    else:
        report(
            "MISSING", "6 composer-discovered-graph.exe", f"not found: {exe}",
            "Build it: cargo build -p composer-cli --bin composer-discovered-graph",
        )

    # 7. reviews.json parses; per-case manifest_provisioning cache dirs exist
    reviews_path = ROOT / "reviews.json"
    reviews_sha256 = None
    reviews_data = None
    if not reviews_path.is_file():
        report(
            "MISSING", "7 reviews.json", f"not found: {reviews_path}",
            "Restore reviews.json at the repo root (see RUN_CONSTRUCT_MODE.md).",
        )
    else:
        reviews_sha256 = hashlib.sha256(reviews_path.read_bytes()).hexdigest()
        try:
            reviews_data = json.loads(reviews_path.read_text(encoding="utf-8"))
            if not isinstance(reviews_data, dict):
                raise ValueError("top level is not a JSON object")
        except (OSError, ValueError) as exc:
            reviews_data = None
            report(
                "FAIL", "7 reviews.json", f"does not parse: {' '.join(str(exc).split())}",
                "Fix reviews.json so it is valid JSON (see RUN_CONSTRUCT_MODE.md).",
            )
        else:
            report(
                "OK", "7 reviews.json",
                f"parses ({len(reviews_data)} case(s): {', '.join(reviews_data)}); sha256={reviews_sha256}",
            )

    if isinstance(reviews_data, dict):
        for case in EXPECTED_CASES:
            entry = reviews_data.get(case)
            label = f"7 caches {case}"
            if not isinstance(entry, dict):
                report("FAIL", label, f"case '{case}' absent from reviews.json",
                       "Add the case to reviews.json (see RUN_CONSTRUCT_MODE.md).")
                continue
            manifest = entry.get("manifest_provisioning")
            if not isinstance(manifest, dict):
                report("FAIL", label, "no manifest_provisioning object",
                       f"Add manifest_provisioning.python_cache/npm_cache for {case} in reviews.json.")
                continue
            missing_dirs = []
            malformed = []
            for key in ("python_cache", "npm_cache"):
                value = manifest.get(key)
                if not isinstance(value, str) or not value.strip():
                    malformed.append(key)
                    continue
                path = Path(value)
                if not path.is_absolute():
                    path = ROOT / path
                if not path.is_dir():
                    missing_dirs.append(f"{key}={path}")
            if malformed:
                report("FAIL", label, f"missing/invalid manifest_provisioning key(s): {', '.join(malformed)}",
                       "Set python_cache/npm_cache paths in reviews.json.")
            elif missing_dirs:
                report("MISSING", label, f"cache dir(s) not on disk: {'; '.join(missing_dirs)}",
                       "Create/restore the cache dirs (see RUN_CONSTRUCT_MODE.md; create_npm_caches_final.py).")
            else:
                report("OK", label, "python_cache and npm_cache dirs exist")

    # 8. SHA256(reviews.json bytes) == reviews_sha256 in each *-owner-attestation.json
    attestation_files = sorted(ROOT.glob("*-owner-attestation.json"))
    if not attestation_files:
        report("MISSING", "8 owner attestations", "no *-owner-attestation.json at repo root",
               "Restore the owner attestation files (see RUN_CONSTRUCT_MODE.md).")
    for path in attestation_files:
        label = f"8 {path.name}"
        if reviews_sha256 is None:
            report("FAIL", label, "cannot verify: reviews.json bytes unavailable",
                   "Restore a readable reviews.json at the repo root.")
            continue
        try:
            attested = json.loads(path.read_text(encoding="utf-8")).get("reviews_sha256")
        except (OSError, ValueError, AttributeError) as exc:
            report("FAIL", label, f"unparseable attestation: {' '.join(str(exc).split())}",
                   "Fix the attestation JSON at the repo root.")
            continue
        if isinstance(attested, str) and attested.lower() == reviews_sha256:
            report("OK", label, f"reviews_sha256 matches reviews.json ({reviews_sha256})")
        else:
            report("FAIL", label, f"reviews_sha256={attested!r} != reviews.json sha256 {reviews_sha256}",
                   f"Update reviews_sha256 in {path.name} to {reviews_sha256}.")

    # 9. Exact construct command from RUN_CONSTRUCT_MODE.md
    construct_command = extract_construct_command()
    if construct_command:
        report("OK", "9 construct command", "extracted from RUN_CONSTRUCT_MODE.md (printed below)")
    else:
        report("FAIL", "9 construct command", "no all-three-cases command block found in RUN_CONSTRUCT_MODE.md",
               "Restore the 'Command to Run' block in RUN_CONSTRUCT_MODE.md.")

    if _failures:
        print(f"Result: FAIL ({len(_failures)} required check(s) failed: {'; '.join(_failures)})")
    else:
        print("Result: PASS (all required checks OK)")

    if construct_command:
        print("\nConstruct command (from RUN_CONSTRUCT_MODE.md):")
        print(construct_command)

    return 1 if _failures else 0


if __name__ == "__main__":
    sys.exit(main())
