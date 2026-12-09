"""Black-box standalone CLI acceptance using only first-party fixtures.

Synthetic repository pins and local review assertions are test data, not
upstream authentication. Run with a known binary digest and pinned cached
Python/Node Docker images. No model, Git acquisition or image pull.
"""
import argparse
import copy
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile


def sha(data):
    return hashlib.sha256(data).hexdigest()


def encode(value):
    return json.dumps(value, ensure_ascii=False, separators=(",", ":")).encode()


def case(input_value, expected):
    return {"input": input_value, "expected_output": expected}


REPO = "https://github.com/example/local-dispatch-fixture.git"
COMMIT = "a" * 40


def capsule(root, name, entry, body):
    dest = root / name
    entries = []
    for filename, data, kind, prefix in [
        (entry, body.encode(), "source", "source"),
        ("LICENSE", b"Locally authored test fixture.\n", "license_evidence", "licenses"),
    ]:
        rel = f"{prefix}/{filename}"
        path = dest / rel
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(data)
        entries.append(dict(source_path=filename, capsule_path=rel, file_kind=kind,
                            size_bytes=len(data), sha256=sha(data)))
    manifest = dict(schema_version=1, capsule_id=name, capability_id=name,
                    description="First-party CLI acceptance fixture", created_at_unix=0,
                    source_repository_url=REPO, source_commit_sha=COMMIT,
                    source_tree_sha=None, dependency_closure_strategy="fixture",
                    files=entries, included_source_files=[entry], included_symbol_ids=[],
                    external_or_unresolved_imports=[], unfollowed_symbol_references=[],
                    license_evidence_files=["LICENSE"], license_review_required=True,
                    boundary_warnings=["Synthetic identity, not upstream provenance"])
    data = encode(manifest)
    (dest / "manifest.json").write_bytes(data)
    return str(dest), sha(data)


def image(name):
    value = os.environ[name]
    if not re.fullmatch(r"sha256:[a-f0-9]{64}", value):
        raise RuntimeError(f"{name} must identify a pinned local image")
    return value


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--exe", type=Path, required=True)
    parser.add_argument("--sha256", required=True)
    args = parser.parse_args()
    exe = args.exe.resolve(strict=True)
    assert sha(exe.read_bytes()) == args.sha256
    python, node = image("COMPOSER_PYTHON_IMAGE_ID"), image("COMPOSER_NODE_IMAGE_ID")
    with tempfile.TemporaryDirectory(prefix="composer-cli-dispatch-") as temp:
        root = Path(temp).resolve()
        target = root / "target"
        target.mkdir()
        readme = target / "README.md"
        readme.write_bytes(b"original target\n")
        before, before_hash = capsule(root, "prepare", "main.py",
            "import json,sys\nx=json.load(sys.stdin)['x']\nprint(json.dumps({'args':[x,5]}))\n")
        after, after_hash = capsule(root, "finish", "main.js",
            "const x=JSON.parse(require('fs').readFileSync(0,'utf8'));console.log(JSON.stringify({total:x.result+1}));\n")
        contracts = [case({"args":[4,5]}, {"result":13}), case({"args":[-4,5]}, {"result":-3})]
        options = dict(components=[
            dict(capsule_root=before, language="python", entrypoint="main.py", runtime_image_id=python,
                 contract_cases=[case({"x":4},{"args":[4,5]}),case({"x":-4},{"args":[-4,5]})]),
            dict(capsule_root=after, language="java_script", entrypoint="main.js", runtime_image_id=node,
                 contract_cases=[case({"result":13},{"total":14}),case({"result":-3},{"total":-2})]),
        ], pipeline_cases=[case({"x":4},{"total":14}),case({"x":-4},{"total":-2})],
                       target_root=str(target), output_root="", license_reviewed=True)
        packet_file, report_file = root / "packet.json", root / "report.json"

        def invoke(packet, report, approved=None):
            pb, rb = encode(packet), encode(report)
            packet_file.write_bytes(pb)
            report_file.write_bytes(rb)
            return subprocess.run([str(exe), "dispatch", approved or sha(pb),
                                   str(packet_file), str(report_file)],
                                  cwd=root, capture_output=True, timeout=120,
                                  encoding="utf-8", errors="replace")

        def reject(packet, report, reason, approved=None):
            output = Path(packet["options"]["output_root"])
            assert not output.exists()
            r = invoke(packet, report, approved)
            assert r.returncode != 0 and not r.stdout.strip() and reason in r.stderr, (
                reason, r.returncode, r.stdout, r.stderr)
            assert not output.exists(), "rejected application was published"
            print("PASS rejection:", reason, "exit", r.returncode, flush=True)

        def packet_for(label, lang, entry, body, runtime):
            middle, manifest_hash = capsule(root, label, entry, body)
            report = dict(discovery_only=True, execution_authorized=False, behavior_verified=False,
                          slots=[dict(slot=1, candidates=[dict(repository=REPO, commit=COMMIT,
                              language=lang, entrypoint=entry, description="local fixture",
                              declared_license="MIT")])])
            review = dict(manifest_sha256=manifest_hash, repository_url=REPO, commit_sha=COMMIT,
                          entrypoint=entry, contracts_sha256=sha(encode(contracts)), runtime_image_id=runtime,
                          source=lang.lower(), target="python", license_reviewed=True,
                          dependency_closure_reviewed=True, interface_reviewed=True,
                          independent_contract_reviewed=True)
            packet = dict(options=copy.deepcopy(options), base_manifest_sha256=[before_hash,after_hash],
                          after_component=0, contracts=contracts,
                          routes=[dict(kind="process_bridge", capsule=middle, review=review)],
                          discovery_binding=dict(slot=1, report_sha256=sha(encode(report))))
            packet["options"]["output_root"] = str(root / f"{label}-output")
            return packet, report

        p, report = packet_for("middle-python","Python","main.py",
            "import json,sys\na,b=json.load(sys.stdin)['args']\nprint(json.dumps({'result':2*a+b}))\n", python)
        j, js_report = packet_for("middle-js","JavaScript","main.js",
            "const [a,b]=JSON.parse(require('fs').readFileSync(0,'utf8')).args;console.log(JSON.stringify({result:2*a+b}));\n", node)
        for packet, rep in [(p,report),(j,js_report)]:
            result = invoke(packet,rep)
            assert result.returncode == 0, (result.returncode,result.stderr)
            v=json.loads(result.stdout)
            assert v["executed_route"]=="process_bridge" and v["integration_verified"]
            assert not v["new_execution_authority_granted"]
            assert v["discovery_binding"]["candidate_identity_matched"]
            assert not v["discovery_binding"]["discovery_granted_authority"]
            verification=v["verification"]
            assert verification["pipeline_cases_passed"]==2
            assert len(verification["components"])==3
            assert all(c["contract_cases_passed"]==2 for c in verification["components"])
            assert Path(verification["evidence_path"]).is_file()
            assert Path(packet["options"]["output_root"]).is_dir()
            print("PASS standalone",packet["routes"][0]["review"]["source"],
                  "6 component contracts, 2 pipeline contracts",flush=True)

        bad=copy.deepcopy(p)
        bad["options"]["output_root"]=str(root/"rejected")
        reject(bad,report,"packet digest","0"*64)
        reject(bad,{},"discovery report digest mismatch")
        wrong=copy.deepcopy(report)
        wrong["slots"][0]["candidates"][0]["commit"]="b"*40
        bad["discovery_binding"]["report_sha256"]=sha(encode(wrong))
        reject(bad,wrong,"exactly one discovered source identity")
        dup=copy.deepcopy(report)
        dup["slots"][0]["candidates"].append(copy.deepcopy(dup["slots"][0]["candidates"][0]))
        bad["discovery_binding"]["report_sha256"]=sha(encode(dup))
        reject(bad,dup,"exactly one discovered source identity")
        bad["discovery_binding"]["report_sha256"]=sha(encode(report))
        bad["routes"][0]["review"]["interface_reviewed"]=False
        reject(bad,report,"no fully reviewed supported adapter route")
        bad["routes"][0]["review"]["interface_reviewed"]=True
        bad["options"]["pipeline_cases"][0]["expected_output"]={"total":15}
        reject(bad,report,"expected final output")
        assert readme.read_bytes()==b"original target\n"
        print("PASS 2 live CLI applications, 6 rejection controls, unchanged target",flush=True)


if __name__=="__main__":
    main()
