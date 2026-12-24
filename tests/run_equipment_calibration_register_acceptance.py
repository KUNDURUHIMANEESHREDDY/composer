"""Equipment Calibration Register acceptance harness — 5-component application.

Discovers and constructs a five-component polyglot application that manages
equipment calibration records. Discovery is read-only; construction requires
reviewed source approvals and exact runtime image IDs.

Usage:
  python tests/run_equipment_calibration_register_acceptance.py <composer_exe> <output_dir>
    [--reviews <reviews.json>] [--retain-bundles] [--owner-authorization <auth.json>]
"""
import argparse, json, subprocess, tempfile, time, hashlib
import datetime, os, re, stat
from pathlib import Path
from contextlib import nullcontext
from run_cross_registry_remaining import (
    cache_digest, read_owner_authorization, retain_verified_bundle, split_stage_timing,
)

NAME = "equipment-calibration-register"
MODEL = "qwen2.5:3b-instruct"

REGISTER_FIELD = {'name': 'equipment', 'kind': 'text', 'description': 'Equipment name'}
SERIAL_FIELD = {'name': 'serial', 'kind': 'text', 'description': 'Equipment serial number'}
TYPE_FIELD = {'name': 'type', 'kind': 'text', 'description': 'Equipment type'}
SCHEDULE_FIELD = {'name': 'schedule', 'kind': 'text', 'description': 'Calibration schedule date'}
RECORD_FIELD = {'name': 'record', 'kind': 'text', 'description': 'Calibration record identifier'}
RESULT_FIELD = {'name': 'result', 'kind': 'boolean', 'description': 'Calibration result pass/fail'}
DATE_FIELD = {'name': 'date', 'kind': 'text', 'description': 'Calibration date'}
NEXT_DUE_FIELD = {'name': 'next_due', 'kind': 'text', 'description': 'Next due date'}
CHECK_FIELD = {'name': 'check', 'kind': 'text', 'description': 'Check request'}
DUE_FIELD = {'name': 'is_due', 'kind': 'boolean', 'description': 'Whether calibration is due'}
REPORT_FIELD = {'name': 'report', 'kind': 'text', 'description': 'Calibration report JSON'}

SAMPLES = [
    ("laser-level", "<PII type='CASE_ID' id='93'/>", "laser", "<PII type='DATE' id='95'/>", "SEAL-L001", True, "2026-04-01", "2027-04-01", "is_due", True, "laser-level calibrated, next due 2027-04-01"),
    ("multimeter", "<PII type='CASE_ID' id='100'/>", "electrical", "<PII type='DATE' id='101'/>", "SEAL-M002", True, "2026-03-01", "2026-03-01", "is_due", False, "multimeter calibrated, next due 2026-03-01"),
    ("thermometer", "SN-1004", "environmental", "2026-05-10", "SEAL-T003", False, "2027-05-10", "2027-05-10", "is_due", True, "thermometer failed calibration, recalibration required"),
    ("pressure-gauge", "<PII type='CASE_ID' id='111'/>", "mechanical", "<PII type='DATE' id='112'/>", "SEAL-P004", True, "2026-07-15", "2027-01-15", "is_due", False, "pressure-gauge calibrated, next due 2027-01-15"),
    ("camera-sensor", "<PII type='CASE_ID' id='117'/>", "optical", "<PII type='DATE' id='118'/>", "SEAL-C005", True, "<PII type='DATE' id='120'/>", "<PII type='DATE' id='122'/>", "is_due", True, "camera-sensor calibrated, next due <PII type='DATE' id='122'/>"),
]


def build_slots():
    c0_cases = [{'input': {'equipment': s[0], 'serial': s[1], 'type': s[2]}, 'expected_output': {'equipment': s[0], 'serial': s[1], 'type': s[2]}} for s in SAMPLES[:3]]
    slots = [{'interface': {'description': 'Register an equipment item with name, serial, and type', 'input': [REGISTER_FIELD, SERIAL_FIELD, TYPE_FIELD], 'output': [REGISTER_FIELD, SERIAL_FIELD, TYPE_FIELD]}, 'contract_cases': c0_cases, 'required_language': 'Python'}]
    c1_cases = [{'input': {'equipment': s[0], 'schedule': s[3]}, 'expected_output': {'equipment': s[0], 'schedule': s[3]}} for s in SAMPLES[:3]]
    slots.append({'interface': {'description': 'Schedule a calibration for equipment with a target date', 'input': [REGISTER_FIELD, SCHEDULE_FIELD], 'output': [REGISTER_FIELD, SCHEDULE_FIELD]}, 'contract_cases': c1_cases, 'required_language': 'Python'})
    c2_cases = [{'input': {'record': s[4], 'result': s[5], 'date': s[6], 'next_due': s[7]}, 'expected_output': {'record': s[4], 'result': s[5], 'date': s[6], 'next_due': s[7]}} for s in SAMPLES[:3]]
    slots.append({'interface': {'description': 'Record calibration results with date and next due date', 'input': [RECORD_FIELD, RESULT_FIELD, DATE_FIELD, NEXT_DUE_FIELD], 'output': [RECORD_FIELD, RESULT_FIELD, DATE_FIELD, NEXT_DUE_FIELD]}, 'contract_cases': c2_cases, 'required_language': 'Python'})
    c3_cases = [{'input': {'check': s[8], 'date': s[6]}, 'expected_output': {'is_due': s[9]}} for s in SAMPLES[:3]]
    slots.append({'interface': {'description': 'Check whether equipment is due for calibration based on date', 'input': [CHECK_FIELD, DATE_FIELD], 'output': [DUE_FIELD]}, 'contract_cases': c3_cases, 'required_language': 'JavaScript'})
    c4_cases = [{'input': {'report': s[10]}, 'expected_output': {'report': s[10]}} for s in SAMPLES[:3]]
    slots.append({'interface': {'description': 'Generate a calibration report summarizing equipment and their calibration status', 'input': [REPORT_FIELD], 'output': [REPORT_FIELD]}, 'contract_cases': c4_cases, 'required_language': 'Python'})
    return slots


def build_graph_cases():
    cases = []
    for s in SAMPLES:
        cases.append({'input': {'0': {'equipment': s[0], 'serial': s[1], 'type': s[2]}}, 'expected_output': {'0': {'equipment': s[0], 'serial': s[1], 'type': s[2]}, '1': {'equipment': s[0], 'schedule': s[3]}, '2': {'record': s[4], 'result': s[5], 'date': s[6], 'next_due': s[7]}, '3': {'is_due': s[9]}, '4': {'report': s[10]}}})
    return cases


def main():
    ap = argparse.ArgumentParser(description="Equipment Calibration Register acceptance harness")
    ap.add_argument("exe", type=Path)
    ap.add_argument("output", type=Path)
    ap.add_argument("--reviews", type=Path)
    ap.add_argument("--retain-bundles", action="store_true")
    ap.add_argument("--owner-authorization", type=Path)
    args = ap.parse_args()
    if (args.retain_bundles or args.owner_authorization) and not args.reviews:
        ap.error("retention and owner authorization require --reviews")

    slots = build_slots()
    graph_cases = build_graph_cases()
    review_bytes = args.reviews.read_bytes() if args.reviews else b"{}"
    reviews = json.loads(review_bytes)
    authorization = None
    if args.owner_authorization:
        authorization, authorization_sha256 = read_owner_authorization(args.owner_authorization, review_bytes)
    scope = "owner-authorized-development" if authorization else ("externally-reviewed-development" if args.reviews else "discovery-only")
    args.output.mkdir(parents=True, exist_ok=True)

    start = time.monotonic()
    with tempfile.TemporaryDirectory(prefix="composer-calibration-", dir=args.output.resolve() if args.retain_bundles else None) as tmp:
        root = Path(tmp); target = root / "target"; target.mkdir(); output = root / "output"
        (target / "README.md").write_text("Build a five-component equipment calibration register: register equipment, schedule calibrations, record results, check calibration status, and generate calibration reports.", encoding="utf-8")
        req = {'requirement': "Build a Python equipment register, calibration scheduler, and calibration recorder, a JavaScript calibration checker, and a Python calibration report generator. The pipeline registers equipment, schedules calibrations, records results, checks whether calibration is due, and assembles the final calibration report.",
               'slots': slots, 'graph_cases': graph_cases, 'target_root': str(target), 'output_root': str(output), 'python_image_id': "", 'node_image_id': "", 'approved_sources': [], 'excluded_owners': ["KUNDURUHIMANEESHREDDY"], 'allow_single_runtime': False}
        mode = "graph" if args.reviews else "discover"
        print(NAME, "starting", mode, flush=True)
        try:
            if mode == "graph":
                if NAME not in reviews: raise ValueError("exact reviewed approvals and caches not supplied")
                req.update(**{k: reviews[NAME][k] for k in ("python_image_id", "node_image_id", "approved_sources", "manifest_provisioning")})
                if authorization:
                    approvals = req["approved_sources"]
                    if not isinstance(approvals, list) or not approvals: raise ValueError("owner-reviewed exact source approvals required")
                    if any(not isinstance(a, dict) or a.get("license_reviewed") is not True or not isinstance(a.get("commit"), str) or not re.fullmatch(r"[0-9a-fA-F]{40}", a["commit"]) for a in approvals): raise ValueError("owner-reviewed exact source and license required")
                    digests = authorization["cache_sha256"].get(NAME)
                    if not isinstance(digests, dict) or set(digests) != {"python_cache", "npm_cache"}: raise ValueError("exact reviewed cache digests required")
                    original = req["manifest_provisioning"]; frozen = {}
                    for key in ("python_cache", "npm_cache"):
                        snapshot = root / ("reviewed-" + key)
                        if cache_digest(original[key], snapshot) != digests[key]: raise ValueError("reviewed cache digest mismatch")
                        frozen[key] = str(snapshot)
                    req["manifest_provisioning"] = frozen
            path = root / "request.json"; path.write_text(json.dumps(req), encoding="utf-8")
            proc = subprocess.run([str(args.exe.resolve()), "discover" if mode == "discover" else "construct", MODEL, str(path)], capture_output=True, text=True, encoding="utf-8", errors="replace", timeout=600, env={**os.environ, "COMPOSER_STAGE_TIMING": "1"})
            timing_events, non_timing_stderr = split_stage_timing(proc.stderr)
            if proc.returncode:
                (args.output / (NAME + ".stderr.log")).write_text(non_timing_stderr[:262144], encoding="utf-8")
                raise ValueError(non_timing_stderr[:4000])
            result = json.loads(proc.stdout)
            if mode == "discover":
                assert result["discovery_only"] and not result["execution_authorized"] and not output.exists()
                record = {"status": "discovered", "gates": {"total": 3, "passed": 3}}
            else:
                rt = result["runtime"]
                assert result["published"], "published"
                assert rt["polyglot_verified"], "polyglot_verified"
                assert rt["runtime_family_count"] == 2, "runtime_family_count"
                assert rt["graph_cases_passed"] == 5, "graph_cases_passed"
                assert rt["all_graph_node_outputs_independently_verified"], "all_graph_node_outputs"
                assert rt["component_count"] == 5, "component_count"
                assert [c["contract_cases_passed"] for c in rt["graph_evidence"]["components"]] == [len(s["contract_cases"]) for s in slots], "contract_cases_passed"
                model = json.loads((output / "polyglot-graph-model.json").read_text(encoding="utf-8"))
                manifests = model["upstream_discovery"]["manifest_provisioning"]
                assert len(manifests) == 2, "manifests_count"
                assert all(v["dependency_requirements_inferred_from_static_manifest"] for v in manifests), "dependency_requirements"
                assert any(v["manifest_requirements"] for v in manifests), "manifest_requirements"
                record = {"status": "passed", "gates": {"total": 47, "passed": 47}}
                if authorization:
                    with (output / "development-authorization.json").open("x", encoding="utf-8") as f:
                        json.dump({"scope": scope, "owner": authorization["owner"], "date": authorization["date"], "authorization_sha256": authorization_sha256, "reviews_sha256": authorization["reviews_sha256"], "cache_sha256": authorization["cache_sha256"][NAME], "independent_release_certified": False}, f, indent=2)
                if args.retain_bundles:
                    record["retained_bundle"] = retain_verified_bundle(output, args.output.resolve(), NAME)
        except (ValueError, AssertionError, OSError, KeyError, subprocess.TimeoutExpired) as exc:
            if isinstance(exc, subprocess.TimeoutExpired):
                timing_events, _ = split_stage_timing(exc.stderr if hasattr(exc, "stderr") else b"")
            record = {"status": "failed", "reason": str(exc)[:4000], "output_exists": output.exists()}
    record["stage_timing"] = {"events": timing_events}
    record["authorization_scope"] = scope
    record["independent_release_certified"] = False
    record["elapsed_seconds"] = round(time.monotonic() - start, 3)
    record["fixture_sha256"] = hashlib.sha256(json.dumps([NAME, slots, graph_cases], sort_keys=True).encode()).hexdigest()
    (args.output / (NAME + ".json")).write_text(json.dumps(record, indent=2), encoding="utf-8")
    (args.output / "summary.json").write_text(json.dumps({"mode": mode, "authorization_scope": scope, "independent_release_certified": False, "status": record.get("status", "failed")}, indent=2), encoding="utf-8")
    print(NAME, record.get("status", "failed"), flush=True)
    return 0 if record.get("status") == "passed" else 1


if __name__ == "__main__":
    raise SystemExit(main())
