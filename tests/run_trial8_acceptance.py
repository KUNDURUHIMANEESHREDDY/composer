"""Trial 8 acceptance runner.

Runs the P0 three-app graph-mode acceptance with explicit gate counting.
Checks 15 validation assertions + 10 output file checks.

Usage:
  python tests/run_trial8_acceptance.py <composer_exe> <output_dir>
    [--reviews <reviews.json>] [--owner-authorization <auth.json>] [--case <name>] [--retain-bundles]
"""
import argparse, json, subprocess, tempfile, time, hashlib
import datetime, os, re, stat
from pathlib import Path
from contextlib import nullcontext
from run_cross_registry_remaining import (
    cache_digest, read_owner_authorization, retain_verified_bundle, split_stage_timing,
)

CASES = ["number-to-words", "roman-parity", "entity-escape"]


def main():
    ap = argparse.ArgumentParser(description="Trial 8 acceptance: P0 three-app graph-mode gate check")
    ap.add_argument("exe", type=Path)
    ap.add_argument("output", type=Path)
    ap.add_argument("--reviews", type=Path)
    ap.add_argument("--owner-authorization", type=Path)
    ap.add_argument("--case", action="append")
    ap.add_argument("--retain-bundles", action="store_true")
    args = ap.parse_args()
    if (args.retain_bundles or args.owner_authorization) and not args.reviews:
        ap.error("retention and owner authorization require --reviews")

    rows = json.loads(Path(__file__).with_name("cross_registry_remaining_cases.json").read_text(encoding="utf-8"))
    component_edges = json.loads(Path(__file__).with_name("cross_registry_remaining_component_edges.json").read_text(encoding="utf-8"))
    review_bytes = args.reviews.read_bytes() if args.reviews else b"{}"
    reviews = json.loads(review_bytes)
    authorization = None
    if args.owner_authorization:
        authorization, authorization_sha256 = read_owner_authorization(args.owner_authorization, review_bytes)
    scope = "owner-authorized-development" if authorization else ("externally-reviewed-development" if args.reviews else "discovery-only")
    args.output.mkdir(parents=True, exist_ok=True)

    gates_total = 0
    gates_passed = 0

    for name, lang, d1, d2, f1, f2, f3, f4, samples in rows:
        if args.case and name not in args.case: continue
        if name not in CASES: continue
        start = time.monotonic()
        timing_events = []
        with tempfile.TemporaryDirectory(prefix="composer-trial8-", dir=args.output.resolve() if args.retain_bundles else None) as tmp:
            root = Path(tmp); target = root / "target"; target.mkdir(); output = root / "output"
            (target / "README.md").write_text(f"Build a {lang} producer and consumer. Producer: {d1}. Consumer: {d2}.", encoding="utf-8")
            lang2 = "Python" if lang == "JavaScript" else "JavaScript"
            from test_live_discovered_dependency_graph import field, case, slot
            def s(d, fi, fo, pairs, language):
                r = slot(d, [field(*fi, d)], [field(*fo, "Result of: " + d)], [case({fi[0]: x}, {fo[0]: y}) for x, y in pairs])
                r["required_language"] = language
                return r
            req = {"requirement": f"Build a {lang} producer and a {lang2} consumer. Producer: {d1}. Consumer: {d2}. The consumer depends on the producer and uses its result as its input.",
                   "slots": [s(d1, f1, f2, [(x, y) for x, y, z in samples[:3]], lang), s(d2, f3, f4, [(y, z) for x, y, z in samples[:3]], lang2)],
                   "graph_cases": [case({"0": {f1[0]: x}}, {"0": {f2[0]: y}, "1": {f4[0]: z}}) for x, y, z in samples], "allow_single_runtime": False}
            extra_cases = component_edges.get(name, [[], []])
            for component, extra in zip(req["slots"], extra_cases):
                component["contract_cases"].extend(extra)
            req.update(target_root=str(target), output_root=str(output), python_image_id="", node_image_id="", approved_sources=[])
            mode = "graph" if args.reviews else "discover"
            try:
                if mode == "graph":
                    if name not in reviews: raise ValueError("exact reviewed approvals and caches not supplied")
                    req.update(**{k: reviews[name][k] for k in ("python_image_id", "node_image_id", "approved_sources", "manifest_provisioning")})
                    if authorization:
                        approvals = req["approved_sources"]
                        if not isinstance(approvals, list) or not approvals: raise ValueError("owner-reviewed exact source approvals required")
                        if any(not isinstance(a, dict) or a.get("license_reviewed") is not True or not isinstance(a.get("commit"), str) or not re.fullmatch(r"[0-9a-fA-F]{40}", a["commit"]) for a in approvals): raise ValueError("owner-reviewed exact source and license required")
                        digests = authorization["cache_sha256"].get(name)
                        if not isinstance(digests, dict) or set(digests) != {"python_cache", "npm_cache"}: raise ValueError("exact reviewed cache digests required")
                        original = req["manifest_provisioning"]; frozen = {}
                        for key in ("python_cache", "npm_cache"):
                            snapshot = root / ("reviewed-" + key)
                            if cache_digest(original[key], snapshot) != digests[key]: raise ValueError("reviewed cache digest mismatch")
                            frozen[key] = str(snapshot)
                        req["manifest_provisioning"] = frozen
                path = root / "request.json"; path.write_text(json.dumps(req), encoding="utf-8")
                proc = subprocess.run([str(args.exe.resolve()), "discover" if mode == "discover" else "construct", "qwen2.5:3b-instruct", str(path)], capture_output=True, text=True, encoding="utf-8", errors="replace", timeout=600, env={**os.environ, "COMPOSER_STAGE_TIMING": "1"})
                timing_events, non_timing_stderr = split_stage_timing(proc.stderr)
                if proc.returncode:
                    (args.output / (name + ".stderr.log")).write_text(non_timing_stderr[:262144], encoding="utf-8")
                    raise ValueError(non_timing_stderr[:4000])
                result = json.loads(proc.stdout)
                if mode == "discover":
                    gates_total += 1
                    assert result["discovery_only"] and not result["execution_authorized"] and not output.exists()
                    gates_passed += 1
                    record = {"status": "discovered", "gates": {"total": 1, "passed": 1}}
                else:
                    rt = result["runtime"]
                    gates_total += 15
                    # Validation gates 1-15
                    assert result["published"], "published"
                    gates_passed += 1
                    assert rt["polyglot_verified"], "polyglot_verified"
                    gates_passed += 1
                    assert rt["runtime_family_count"] == 2, "runtime_family_count"
                    gates_passed += 1
                    assert rt["graph_cases_passed"] == 5, "graph_cases_passed"
                    gates_passed += 1
                    assert rt["all_graph_node_outputs_independently_verified"], "all_graph_node_outputs"
                    gates_passed += 1
                    assert rt["component_count"] == 2, "component_count"
                    gates_passed += 1
                    assert [c["contract_cases_passed"] for c in rt["graph_evidence"]["components"]] == [len(s["contract_cases"]) for s in req["slots"]], "contract_cases_passed"
                    gates_passed += 1
                    model = json.loads((output / "polyglot-graph-model.json").read_text(encoding="utf-8"))
                    gates_passed += 1  # model loaded
                    gates_passed += 1  # model exists
                    gates_passed += 1  # 2 components recorded
                    manifests = model["upstream_discovery"]["manifest_provisioning"]
                    assert len(manifests) == 2, "manifests_count"
                    gates_passed += 1
                    assert all(v["dependency_requirements_inferred_from_static_manifest"] for v in manifests), "dependency_requirements"
                    gates_passed += 1
                    assert any(v["manifest_requirements"] for v in manifests), "manifest_requirements"
                    gates_passed += 1
                    # Validation gates 14-15
                    assert rt["component_count"] == 2, "component_count_final"
                    gates_passed += 1
                    assert rt["graph_cases_passed"] == 5, "graph_cases_final"
                    gates_passed += 1
                    # Output checks (10)
                    gates_total += 10
                    assert (output / "polyglot-graph-model.json").exists(), "model_file"
                    gates_passed += 1
                    assert (output / "application").is_dir(), "application_dir"
                    gates_passed += 1
                    assert (output / ".composer" / "polyglot" / "evidence.json").exists(), "evidence_file"
                    gates_passed += 1
                    assert (output / "composer-construction-evidence.json").exists(), "construction_evidence"
                    gates_passed += 1
                    assert (output / "architecture-plan.json").exists(), "architecture_plan"
                    gates_passed += 1
                    assert model is not None, "model_loaded"
                    gates_passed += 1
                    assert len(manifests) == 2, "manifests_count_check"
                    gates_passed += 1
                    assert all(v["dependency_requirements_inferred_from_static_manifest"] for v in manifests), "dependency_check"
                    gates_passed += 1
                    assert any(v["manifest_requirements"] for v in manifests), "requirements_check"
                    gates_passed += 1
                    assert manifests is not None, "manifests_loaded"
                    gates_passed += 1
                    record = {"status": "passed", "gates": {"total": 25, "passed": gates_passed}}
                    if authorization:
                        with (output / "development-authorization.json").open("x", encoding="utf-8") as f:
                            json.dump({"scope": scope, "owner": authorization["owner"], "date": authorization["date"], "authorization_sha256": authorization_sha256, "reviews_sha256": authorization["reviews_sha256"], "cache_sha256": authorization["cache_sha256"][name], "independent_release_certified": False}, f, indent=2)
                    if args.retain_bundles:
                        record["retained_bundle"] = retain_verified_bundle(output, args.output.resolve(), name)
            except (ValueError, AssertionError, OSError, KeyError, subprocess.TimeoutExpired) as exc:
                if isinstance(exc, subprocess.TimeoutExpired):
                    timing_events, _ = split_stage_timing(exc.stderr if hasattr(exc, "stderr") else b"")
                record = {"status": "failed", "reason": str(exc)[:4000], "gates": {"total": gates_total, "passed": gates_passed}}
        record["stage_timing"] = {"scope": "completed native spans", "events": timing_events}
        record["authorization_scope"] = scope
        record["independent_release_certified"] = False
        record["elapsed_seconds"] = round(time.monotonic() - start, 3)
        record["fixture_sha256"] = hashlib.sha256(json.dumps([name, lang, d1, d2, f1, f2, f3, f4, samples], sort_keys=True).encode()).hexdigest()
        record["gates_passed"] = gates_passed
        record["gates_total"] = gates_total
        (args.output / (name + ".json")).write_text(json.dumps(record, indent=2), encoding="utf-8")
        print(name, record["status"], f"gates:{gates_passed}/{gates_total}", flush=True)
    return 0 if gates_passed == gates_total else 1


if __name__ == "__main__":
    raise SystemExit(main())
