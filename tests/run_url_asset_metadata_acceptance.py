"""Five-component URL Asset Metadata acceptance harness.

Discovers and constructs a five-component polyglot application that extracts
metadata from a URL. Discovery is read-only; construction requires reviewed
source approvals and exact runtime image IDs.

Usage:
  python tests/run_url_asset_metadata_acceptance.py <composer_exe> <output_dir>
    [--reviews <reviews.json>] [--case <name>]
    [--retain-bundles] [--owner-authorization <auth.json>]
"""
import argparse, json, subprocess, tempfile, time, hashlib
import datetime, os, re, stat
from pathlib import Path
from contextlib import nullcontext
from run_cross_registry_remaining import (
    cache_digest, read_owner_authorization, retain_verified_bundle, split_stage_timing,
)

STAGE_PREFIX = "COMPOSER_STAGE_TIMING "
STAGES = {"model_api","architecture_inference","atomic_publication","discovery","graph_binding",
          "source_acquisition","source_analysis","dependency_provisioning","candidate_selection",
          "materialization","component_preflight","graph_verification","pinned_source_inspection","callable_preflight"}

NAME = "url-asset-metadata"
MODEL = "qwen2.5:3b-instruct"

# Five independently specified component interfaces for URL Asset Metadata.
#
# Component 0: URL Parser (Python) - parse a URL string into components.
# Component 1: URL Normalizer (Python) - canonicalize a URL.
# Component 2: Host Validator (JavaScript) - validate a hostname.
# Component 3: Path Analyzer (JavaScript) - analyze URL path segments.
# Component 4: Metadata Assembler (Python) - assemble final metadata object.
#
# Pipeline: URL -> Parser -> Normalizer -> Host Validator -> Path Analyzer -> Assembler

URL_FIELD = {"name": "url", "kind": "text", "description": "URL string to parse"}
SCHEME_FIELD = {"name": "scheme", "kind": "text", "description": "URL scheme (http, https, etc.)"}
HOST_FIELD = {"name": "host", "kind": "text", "description": "URL hostname"}
PORT_FIELD = {"name": "port", "kind": "integer", "description": "URL port number"}
PATH_FIELD = {"name": "path", "kind": "text", "description": "URL path"}
QUERY_FIELD = {"name": "query", "kind": "text", "description": "URL query string"}
FRAGMENT_FIELD = {"name": "fragment", "kind": "text", "description": "URL fragment identifier"}
NORMALIZED_FIELD = {"name": "normalized", "kind": "text", "description": "Normalized canonical URL"}
VALID_FIELD = {"name": "valid", "kind": "boolean", "description": "Whether the hostname is valid"}
REASON_FIELD = {"name": "reason", "kind": "text", "description": "Validation reason message"}
DEPTH_FIELD = {"name": "depth", "kind": "integer", "description": "Number of path segments"}
SEGMENTS_FIELD = {"name": "segments", "kind": "text", "description": "Comma-separated path segments"}
EXTENSION_FIELD = {"name": "has_extension", "kind": "boolean", "description": "Whether last segment has a file extension"}
METADATA_FIELD = {"name": "metadata", "kind": "text", "description": "Assembled metadata JSON string"}

SAMPLES = [
    ("https://example.com/page.html?query=1#section",
     {"scheme": "https", "host": "example.com", "port": 443, "path": "/page.html", "query": "query=1", "fragment": "section"},
     "https://example.com/page.html?query=1",
     True, "valid hostname", 2, "page.html", True,
     "https://example.com/page.html?query=1#section"),
    ("http://sub.domain.org:8080/api/v1/users?name=abc",
     {"scheme": "http", "host": "sub.domain.org", "port": 8080, "path": "/api/v1/users", "query": "name=abc", "fragment": ""},
     "http://sub.domain.org:8080/api/v1/users?name=abc",
     True, "valid hostname", 4, "api,v1,users", True,
     "http://sub.domain.org:8080/api/v1/users?name=abc"),
    ("ftp://files.example.com/archive.zip",
     {"scheme": "ftp", "host": "files.example.com", "port": 21, "path": "/archive.zip", "query": "", "fragment": ""},
     "ftp://files.example.com/archive.zip",
     True, "valid hostname", 1, "archive.zip", True,
     "ftp://files.example.com/archive.zip"),
    ("https://example.com:443/",
     {"scheme": "https", "host": "example.com", "port": 443, "path": "/", "query": "", "fragment": ""},
     "https://example.com/",
     True, "valid hostname", 1, "", False,
     "https://example.com/"),
    ("http://localhost:3000/test",
     {"scheme": "http", "host": "localhost", "port": 3000, "path": "/test", "query": "", "fragment": ""},
     "http://localhost:3000/test",
     True, "valid hostname", 1, "test", False,
     "http://localhost:3000/test"),
]

# Component contract cases: first 3 samples per component.
# Component 0 (URL Parser): url -> scheme, host, port, path, query, fragment
# Component 1 (URL Normalizer): url -> normalized
# Component 2 (Host Validator): host -> valid, reason
# Component 3 (Path Analyzer): path -> depth, segments, has_extension
# Component 4 (Metadata Assembler): scheme, host, normalized, valid, depth, has_extension -> metadata

def build_slots():
    slots = []
    # Component 0: URL Parser
    c0_cases = [
        ({"url": s[0]}, {k: s[1][k] for k in ["scheme", "host", "port", "path", "query", "fragment"]})
        for s in SAMPLES[:3]
    ]
    slots.append({
        "interface": {
            "description": "Parse a URL string into scheme, host, port, path, query, and fragment components",
            "input": [URL_FIELD],
            "output": [SCHEME_FIELD, HOST_FIELD, PORT_FIELD, PATH_FIELD, QUERY_FIELD, FRAGMENT_FIELD],
        },
        "contract_cases": [
            {"input": inp, "expected_output": out} for inp, out in c0_cases
        ],
        "required_language": "Python",
    })
    # Component 1: URL Normalizer
    c1_cases = [
        ({"url": s[0]}, {"normalized": s[2]})
        for s in SAMPLES[:3]
    ]
    slots.append({
        "interface": {
            "description": "Normalize a URL to its canonical form (default port removal, fragment stripping)",
            "input": [URL_FIELD],
            "output": [NORMALIZED_FIELD],
        },
        "contract_cases": [
            {"input": inp, "expected_output": out} for inp, out in c1_cases
        ],
        "required_language": "Python",
    })
    # Component 2: Host Validator
    c2_cases = [
        ({"host": s[1]["host"]}, {"valid": s[3], "reason": s[4]})
        for s in SAMPLES[:3]
    ]
    slots.append({
        "interface": {
            "description": "Validate whether a hostname is well-formed and resolvable in principle",
            "input": [HOST_FIELD],
            "output": [VALID_FIELD, REASON_FIELD],
        },
        "contract_cases": [
            {"input": inp, "expected_output": out} for inp, out in c2_cases
        ],
        "required_language": "JavaScript",
    })
    # Component 3: Path Analyzer
    c3_cases = [
        ({"path": s[1]["path"]}, {"depth": s[5], "segments": s[6], "has_extension": s[7]})
        for s in SAMPLES[:3]
    ]
    slots.append({
        "interface": {
            "description": "Analyze a URL path: depth, segment list, and file-extension presence",
            "input": [PATH_FIELD],
            "output": [DEPTH_FIELD, SEGMENTS_FIELD, EXTENSION_FIELD],
        },
        "contract_cases": [
            {"input": inp, "expected_output": out} for inp, out in c3_cases
        ],
        "required_language": "JavaScript",
    })
    # Component 4: Metadata Assembler
    c4_cases = [
        ({"scheme": s[1]["scheme"], "host": s[1]["host"], "normalized": s[2], "valid": s[3], "depth": s[5], "has_extension": s[7]},
         {"metadata": s[8]})
        for s in SAMPLES[:3]
    ]
    slots.append({
        "interface": {
            "description": "Assemble parsed URL metadata into a final metadata JSON object",
            "input": [SCHEME_FIELD, HOST_FIELD, NORMALIZED_FIELD, VALID_FIELD, DEPTH_FIELD, EXTENSION_FIELD],
            "output": [METADATA_FIELD],
        },
        "contract_cases": [
            {"input": inp, "expected_output": out} for inp, out in c4_cases
        ],
        "required_language": "Python",
    })
    return slots


def build_graph_cases():
    cases = []
    for s in SAMPLES:
        cases.append({
            "input": {"0": {"url": s[0]}},
            "expected_output": {
                "0": {k: s[1][k] for k in ["scheme", "host", "port", "path", "query", "fragment"]},
                "1": {"normalized": s[2]},
                "2": {"valid": s[3], "reason": s[4]},
                "3": {"depth": s[5], "segments": s[6], "has_extension": s[7]},
                "4": {"metadata": s[8]},
            },
        })
    return cases


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("exe", type=Path)
    ap.add_argument("output", type=Path)
    ap.add_argument("--reviews", type=Path)
    ap.add_argument("--case", action="append")
    ap.add_argument("--retain-bundles", action="store_true", help="Retain publications only after all construction assertions pass")
    ap.add_argument("--owner-authorization", type=Path, help="Explicit owner attestation for isolated development only; not release certification")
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
    totals = {}
    cases_to_run = [NAME] if not args.case else args.case
    for case_name in cases_to_run:
        if case_name != NAME:
            continue
        start = time.monotonic()
        timing_events = []
        with tempfile.TemporaryDirectory(prefix="composer-url-asset-", dir=args.output.resolve() if args.retain_bundles else None) as tmp:
            root = Path(tmp)
            target = root / "target"
            target.mkdir()
            output = root / "output"
            (target / "README.md").write_text(
                "Build a five-component URL Asset Metadata application: parse, normalize, validate host, analyze path, assemble metadata.",
                encoding="utf-8",
            )
            req = {
                "requirement": (
                    "Build a Python URL parser and normalizer, a JavaScript host validator and path analyzer, "
                    "and a Python metadata assembler. The pipeline parses a URL into components, normalizes it, "
                    "validates the hostname, analyzes the path, and assembles final metadata. Each component depends "
                    "on the previous component's output."
                ),
                "slots": slots,
                "graph_cases": graph_cases,
                "target_root": str(target),
                "output_root": str(output),
                "python_image_id": "",
                "node_image_id": "",
                "approved_sources": [],
                "excluded_owners": ["KUNDURUHIMANEESHREDDY"],
                "allow_single_runtime": False,
            }
            mode = "graph" if args.reviews else "discover"
            print(case_name, "starting", mode, flush=True)
            try:
                if mode == "graph":
                    if case_name not in reviews:
                        raise ValueError("exact reviewed approvals and caches not supplied")
                    req.update(**{k: reviews[case_name][k] for k in ("python_image_id", "node_image_id", "approved_sources", "manifest_provisioning")})
                    if authorization:
                        approvals = req["approved_sources"]
                        if not isinstance(approvals, list) or not approvals:
                            raise ValueError("owner-reviewed exact source approvals required")
                        if any(not isinstance(a, dict) or a.get("license_reviewed") is not True
                               or not isinstance(a.get("commit"), str) or not re.fullmatch(r"[0-9a-fA-F]{40}", a["commit"])
                               for a in approvals):
                            raise ValueError("owner-reviewed exact source and license required")
                        digests = authorization["cache_sha256"].get(case_name)
                        if not isinstance(digests, dict) or set(digests) != {"python_cache", "npm_cache"}:
                            raise ValueError("exact reviewed cache digests required")
                        original = req["manifest_provisioning"]
                        frozen = {}
                        for key in ("python_cache", "npm_cache"):
                            snapshot = root / ("reviewed-" + key)
                            if cache_digest(original[key], snapshot) != digests[key]:
                                raise ValueError("reviewed cache digest mismatch")
                            frozen[key] = str(snapshot)
                        req["manifest_provisioning"] = frozen
                path = root / "request.json"
                path.write_text(json.dumps(req), encoding="utf-8")
                proc = subprocess.run(
                    [str(args.exe.resolve()), "discover" if mode == "discover" else "construct", MODEL, str(path)],
                    capture_output=True, text=True, encoding="utf-8", errors="replace",
                    timeout=600, env={**os.environ, "COMPOSER_STAGE_TIMING": "1"},
                )
                timing_events, non_timing_stderr = split_stage_timing(proc.stderr)
                if proc.returncode:
                    (args.output / (case_name + ".stderr.log")).write_text(non_timing_stderr[:262144], encoding="utf-8")
                    raise ValueError(non_timing_stderr[:4000])
                result = json.loads(proc.stdout)
                proof = {"result": result}
                if mode == "discover":
                    assert result["discovery_only"] and not result["execution_authorized"] and not output.exists()
                    record = {"status": "discovered", "proof": proof}
                else:
                    rt = result["runtime"]
                    assert result["published"] and rt["polyglot_verified"] and rt["runtime_family_count"] == 2
                    assert rt["graph_cases_passed"] == 5 and rt["all_graph_node_outputs_independently_verified"]
                    assert rt["component_count"] == 5
                    assert [c["contract_cases_passed"] for c in rt["graph_evidence"]["components"]] == [len(s["contract_cases"]) for s in slots]
                    model = json.loads((output / "polyglot-graph-model.json").read_text(encoding="utf-8"))
                    manifests = model["upstream_discovery"]["manifest_provisioning"]
                    assert len(manifests) == 2 and all(v["dependency_requirements_inferred_from_static_manifest"] for v in manifests) and any(v["manifest_requirements"] for v in manifests)
                    record = {"status": "passed", "proof": proof, "model": model}
                    if authorization:
                        with (output / "development-authorization.json").open("x", encoding="utf-8") as f:
                            json.dump({"scope": scope, "owner": authorization["owner"], "date": authorization["date"],
                                       "authorization_sha256": authorization_sha256, "reviews_sha256": authorization["reviews_sha256"],
                                       "cache_sha256": authorization["cache_sha256"][case_name],
                                       "independent_release_certified": False}, f, indent=2)
                    if args.retain_bundles:
                        record["retained_bundle"] = retain_verified_bundle(output, args.output.resolve(), case_name)
            except (ValueError, AssertionError, OSError, KeyError, subprocess.TimeoutExpired) as exc:
                if isinstance(exc, subprocess.TimeoutExpired):
                    timing_events, _ = split_stage_timing(exc.stderr)
                record = {"status": "failed", "reason": str(exc)[:4000], "output_exists": output.exists()}
        record["stage_timing"] = {"scope": "completed native spans; inclusive, nested durations are not additive", "events": timing_events}
        record["authorization_scope"] = scope
        record["independent_release_certified"] = False
        if authorization:
            record["owner_authorization_sha256"] = authorization_sha256
        record["elapsed_seconds"] = round(time.monotonic() - start, 3)
        record["fixture_sha256"] = hashlib.sha256(json.dumps([NAME, slots, graph_cases], sort_keys=True).encode()).hexdigest()
        record["component_contract_sha256"] = hashlib.sha256(json.dumps([s["contract_cases"] for s in slots], sort_keys=True).encode()).hexdigest()
        (args.output / (case_name + ".json")).write_text(json.dumps(record, indent=2), encoding="utf-8")
        status = record["status"]
        totals[status] = totals.get(status, 0) + 1
        (args.output / "summary.json").write_text(json.dumps({"mode": mode, "authorization_scope": scope, "independent_release_certified": False, "completed": sum(totals.values()), "totals": totals, "live_applications_verified": totals.get("passed", 0)}, indent=2), encoding="utf-8")
        print(case_name, status, flush=True)
    return 0 if totals.get("passed" if args.reviews else "discovered", 0) == sum(totals.values()) else 1


if __name__ == "__main__":
    raise SystemExit(main())
