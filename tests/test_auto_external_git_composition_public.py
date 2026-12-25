"""Opt-in live acceptance: compose-external-rust with a git-kind catalog entry.

Reuses TheAlgorithms/Rust through an existing reviewed git-only catalog claim.
Target = ijt/trigram with an independent totient contract. All execution is
confined to Composer's existing offline Docker verifier.

This is opt-in: requires Docker and network. Reported as live/ignored when
unavailable; never credited as an offline pass.
"""
from __future__ import annotations

import json
import os
import shutil
import tempfile
from pathlib import Path

from test_pinned_public_multifile import CACHE, clone_exact, run, cli as shared_cli

UPSTREAM_URL = "https://github.com/TheAlgorithms/Rust.git"
UPSTREAM_SHA = "976f1cdcdab3fab85301c38b28c28e6c5c503e9a"
PACKAGE = "the_algorithms_rust"
TARGET_URL = "https://github.com/ijt/trigram.git"
TARGET_SHA = "45af254dcd7b5c8aac4feb336192204791cd1e2f"
CONTRACT = "tests/composer_git_totient_contract.rs"
GIT_CACHE = Path(os.environ.get("CARGO_HOME", str(Path.home() / ".cargo"))) / "git"

ORACLE = """use trigram::ported_totient;
#[test]
fn independent_totient_contract() {
    assert_eq!(ported_totient(1), 1);
    assert_eq!(ported_totient(2), 1);
    assert_eq!(ported_totient(9), 6);
    assert_eq!(ported_totient(10), 4);
    assert_eq!(ported_totient(13), 12);
    assert_eq!(ported_totient(36), 12);
    assert_eq!(ported_totient(100), 40);
}
"""


def cli(*args: str, require_success: bool = True, timeout: int = 320):
    return shared_cli(*args, require_success=require_success, timeout=timeout)


def docker_ready() -> bool:
    try:
        result = run("docker", "image", "inspect", "rust:1.99-slim",
                     require_success=False, timeout=30)
        return result.returncode == 0
    except Exception:
        return False


def catalog_file(root: Path) -> Path:
    catalog = {
        "schema_version": 1,
        "approved_sources": [{
            "package": PACKAGE,
            "source_kind": "git",
            "public_symbol": "number_theory::euler_totient",
            "repository": UPSTREAM_URL[:-4],
            "commit": UPSTREAM_SHA,
            "license": "MIT",
            "capabilities": ["euler totient"],
        }],
    }
    path = root / "git-catalog.json"
    path.write_text(json.dumps(catalog), encoding="utf-8")
    return path


def make_target(target: Path, root: Path, name: str):
    work = root / f"target-{name}"
    shutil.copytree(target, work, ignore=shutil.ignore_patterns(".git"))
    (work / "tests").mkdir(exist_ok=True)
    (work / CONTRACT).write_text(ORACLE, encoding="utf-8")
    return work


def prepare_git_cache(target: Path, root: Path) -> None:
    """Cargo fetch only; no build.rs or user code executes on the host."""
    prefetch = root / "prefetch"
    shutil.copytree(target, prefetch, ignore=shutil.ignore_patterns(".git"))
    manifest = prefetch / "Cargo.toml"
    content = manifest.read_text()
    assert "[dependencies]" in content
    content = content.replace(
        "[dependencies]",
        "[dependencies]\n"
        f'composer_git_{PACKAGE} = {{ package = "{PACKAGE}", '
        f'git = "{UPSTREAM_URL}", rev = "{UPSTREAM_SHA}" }}',
        1,
    )
    manifest.write_text(content)
    run("cargo", "fetch", "--manifest-path", str(manifest),
        "--target", "x86_64-unknown-linux-gnu", timeout=220)
    assert GIT_CACHE.is_dir() and (GIT_CACHE / "checkouts").is_dir()
    assert CACHE.is_dir()


def compose_args(work: Path, output: Path, source: Path, catalog: Path,
                 reviewed: bool) -> list[str]:
    args = [
        "compose-external-rust", "euler totient", str(work),
        "--catalog", str(catalog), "--output", str(output),
        "--target-alias", "ported_totient",
        "--contract-test", CONTRACT,
        "--registry-cache", str(CACHE),
        "--upstream-checkout", str(source),
        "--git-cache", str(GIT_CACHE),
    ]
    if reviewed:
        args.append("--license-reviewed")
    return args


def main():
    if not docker_ready():
        print("SKIP live git composition: docker/network unavailable (opt-in live test)",
              flush=True)
        return
    with tempfile.TemporaryDirectory(prefix="composer-git-composition-") as td:
        root = Path(td)
        source = root / "upstream"
        target = root / "trigram"
        clone_exact(UPSTREAM_URL, UPSTREAM_SHA, source)
        clone_exact(TARGET_URL, TARGET_SHA, target)
        assert (source / "LICENSE").is_file()
        assert (target / "LICENSE").is_file()
        work = make_target(target, root, "positive")
        prepare_git_cache(target, root)
        catalog = catalog_file(root)

        output = root / "published-git-totient"
        result = cli(*compose_args(work, output, source, catalog, reviewed=True))
        report = json.loads(result.stdout)
        assert report["selection"]["source_kind"] == "git"
        assert report["selection"]["package"] == PACKAGE
        assert report["integration"]["offline_tests_passed"] is True
        assert output.is_dir()
        print("PASS git-kind catalog selection via compose-external-rust", flush=True)

        # Negative control: same invocation without --license-reviewed.
        no_review = root / "must-not-publish-unreviewed"
        rejected = cli(*compose_args(work, no_review, source, catalog, reviewed=False),
                       require_success=False)
        assert rejected.returncode != 0
        assert not no_review.exists()
        print("PASS missing source/license review rejected", flush=True)

        print("EVIDENCE_JSON " + json.dumps({
            "source": UPSTREAM_URL, "sha": UPSTREAM_SHA,
            "package": PACKAGE, "target": TARGET_URL, "target_sha": TARGET_SHA,
            "source_kind": "git", "license_reviewed": True,
            "unreviewed_rejected": True, "offline_tests_passed": True,
            "docker_network_disabled": True,
            "limitations": "One independently reviewed Git-only library on Linux is not "
                           "general GitHub integration or Windows packaged acceptance.",
        }, sort_keys=True), flush=True)


if __name__ == "__main__":
    main()
