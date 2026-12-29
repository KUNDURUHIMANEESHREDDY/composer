#!/usr/bin/env python3
"""Discovery failure cataloger.

Runs `composer discover` on unfamiliar unary tasks and records where each
fails: search, ranking, extraction, adapter, or test.
"""
import json, subprocess, sys, tempfile, os
from pathlib import Path

COMPOSER = Path(sys.argv[1]) if len(sys.argv) > 1 else Path("target/debug/composer.exe")
MODEL = "qwen2.5:3b-instruct"
OUTDIR = Path(sys.argv[2]) if len(sys.argv) > 2 else Path("test_output/discovery_catalog")
OUTDIR.mkdir(parents=True, exist_ok=True)

TASKS = [
    ("validate-email", "Validate whether a string is a valid email address",
     "address", "text", "valid", "boolean", "Python"),
    ("sha256-digest", "Compute SHA-256 hex digest of text",
     "text", "text", "digest", "text", "Python"),
    ("markdown-to-html", "Convert Markdown text to HTML",
     "markdown", "text", "html", "text", "Python"),
    ("uuid-validate", "Check whether a string is a valid UUID v4 format",
     "candidate", "text", "valid", "boolean", "JavaScript"),
    ("base64-encode", "Encode text to Base64",
     "text", "text", "encoded", "text", "Python"),
    ("iso-date-parse", "Parse an ISO 8601 date string into components",
     "date_string", "text", "components", "text", "Python"),
    ("strip-html-tags", "Strip HTML tags from text",
     "html", "text", "plain", "text", "JavaScript"),
    ("snake-to-camel", "Convert a snake_case identifier to camelCase",
     "identifier", "text", "result", "text", "Python"),
]

def field(name, desc, kind):
    return {"name": name, "description": desc, "kind": kind}

def slot_for(task):
    name, desc, in_name, in_kind, out_name, out_kind, lang = task
    return {
        "interface": {
            "description": desc,
            "input": [field(in_name, f"Input {in_name}", in_kind)],
            "output": [field(out_name, f"Output {out_name}", out_kind)],
        },
        "required_language": lang,
        "contract_cases": [],
    }

def make_request(group_name, tasks):
    slots = [slot_for(t) for t in tasks]
    return {
        "requirement": f"Build components for: {'; '.join(t[1] for t in tasks)}.",
        "slots": slots,
        "graph_cases": [],
        "target_root": str(Path(tempfile.mkdtemp()) / "target"),
        "output_root": str(Path(tempfile.mkdtemp()) / "output"),
        "python_image_id": "",
        "node_image_id": "",
        "approved_sources": [],
        "excluded_owners": ["KUNDURUHIMANEESHREDDY"],
        "allow_single_runtime": False,
    }

def categorize(slot, slot_diag):
    candidates = slot.get("candidates", []) or []
    preflight = slot.get("protocol_preflight", []) or []
    pool_len = len(candidates)
    budget_exhausted = slot_diag.get("metadata_budget_exhausted", False)
    search_incomplete = slot_diag.get("search_incomplete", False)
    query_inference_failed = slot_diag.get("query_inference_failed", False)
    protocol_rejected = slot_diag.get("protocol_rejected", 0)

    for p in preflight:
        if p.get("behavior_verified") is True:
            return "test", "behavior verified but construction test needed"
    if pool_len > 0:
        any_route = any(
            ((p.get("adapter_assessment") or {}).get("existing_supported_route") not in (None, ""))
            for p in preflight
        )
        if not any_route:
            return "adapter", f"{pool_len} candidates, no supported adapter route"
    if protocol_rejected > 0 and pool_len == 0:
        return "extraction", f"{protocol_rejected} rejected at protocol inspection"
    if pool_len > 0:
        ranking = slot_diag.get("ranking_evidence", []) or []
        any_ranked = any(
            (r.get("metadata_match_score") or 0) > 0
            for r in ranking
        )
        if not any_ranked:
            for r in ranking:
                for obs in (r.get("callable_observations") or []):
                    if (obs.get("callable_name_match_score") or 0) > 0:
                        any_ranked = True
                        break
                if any_ranked:
                    break
        if not any_ranked:
            return "ranking", f"{pool_len} candidates found, none meaningfully ranked"
    if pool_len == 0:
        if query_inference_failed:
            return "search", "query inference failed (LLM unavailable)"
        if budget_exhausted or search_incomplete:
            return "search", "search incomplete / metadata budget exhausted"
        return "search", "0 candidates found from all registry routes"
    return "pass", f"{pool_len} candidates discovered"

results = []
for gi in range(0, len(TASKS), 4):
    group = TASKS[gi:gi+4]
    group_name = f"group{gi//4}"
    req = make_request(group_name, group)
    req_path = OUTDIR / f"{group_name}.request.json"
    req_path.parent.mkdir(parents=True, exist_ok=True)
    req_path.write_text(json.dumps(req, indent=2), encoding="utf-8")
    print(f"=== {group_name} ({len(group)} slots) ===", flush=True)
    try:
        proc = subprocess.run(
            [str(COMPOSER), "discover", MODEL, str(req_path)],
            capture_output=True, timeout=600,
        )
        if proc.returncode != 0:
            err = (proc.stderr or b"").decode("utf-8", errors="replace")[:2000]
            print(f"  COMMAND FAILED rc={proc.returncode}: {err[:200]}", flush=True)
            for t in group:
                results.append((t[0], "command", err[:500]))
            continue
        stdout = (proc.stdout or b"").decode("utf-8", errors="replace")
        if not stdout.strip():
            print(f"  EMPTY STDOUT", flush=True)
            for t in group:
                results.append((t[0], "search", "empty stdout"))
            continue
        try:
            result = json.loads(stdout)
        except json.JSONDecodeError as e:
            print(f"  JSON PARSE ERROR: {e}; first 200: {stdout[:200]}", flush=True)
            for t in group:
                results.append((t[0], "search", f"json parse error: {e}"))
            continue
        if not isinstance(result, dict):
            print(f"  UNEXPECTED RESULT TYPE: {type(result)}; first 200: {stdout[:200]}", flush=True)
            for t in group:
                results.append((t[0], "search", f"unexpected type {type(result).__name__}"))
            continue
        slots = result.get("slots", []) or []
        diag_list = result.get("discovery_diagnostics", []) or []
        for i, t in enumerate(group):
            slot = slots[i] if i < len(slots) else {}
            slot_diag = diag_list[i] if i < len(diag_list) else {}
            stage, detail = categorize(slot, slot_diag)
            results.append((t[0], stage, detail))
            print(f"  {t[0]:20s} -> {stage:12s} | {detail[:80]}", flush=True)
    except subprocess.TimeoutExpired:
        print(f"  TIMEOUT", flush=True)
        for t in group:
            results.append((t[0], "search", "timeout"))
    except Exception as e:
        print(f"  ERROR: {e}", flush=True)
        for t in group:
            results.append((t[0], "error", str(e)[:500]))

from collections import Counter
print("\n=== DISCOVERY FAILURE CATALOG ===")
stages = Counter(r[1] for r in results)
for stage, count in stages.most_common():
    print(f"  {stage}: {count}")
print("\nPer-task:")
for name, stage, detail in results:
    print(f"  {name:20s} -> {stage:12s} | {detail[:80]}")
most_common = stages.most_common(1)[0] if stages else ("none", 0)
print(f"\nMOST COMMON FAILURE: {most_common[0]} ({most_common[1]} tasks)")
catalog = {
    "tasks": [{"name": t[0], "description": t[1], "language": t[6]} for t in TASKS],
    "results": [{"name": n, "stage": s, "detail": d} for n, s, d in results],
    "most_common_failure": most_common[0],
}
(OUTDIR / "catalog.json").write_text(json.dumps(catalog, indent=2), encoding="utf-8")
print(f"\nCatalog written to {OUTDIR / 'catalog.json'}")
