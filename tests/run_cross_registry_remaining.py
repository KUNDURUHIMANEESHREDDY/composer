"""Run nine previously specified benchmark fixtures; no automatic source approval."""
import argparse,json,subprocess,tempfile,time,hashlib
from pathlib import Path
from test_live_discovered_dependency_graph import field,case,slot
def main():
    ap=argparse.ArgumentParser();ap.add_argument("exe",type=Path);ap.add_argument("output",type=Path)
    ap.add_argument("--reviews",type=Path);ap.add_argument("--case",action="append");args=ap.parse_args()
    rows=json.loads(Path(__file__).with_name("cross_registry_remaining_cases.json").read_text(encoding="utf-8"))
    component_edges=json.loads(Path(__file__).with_name("cross_registry_remaining_component_edges.json").read_text(encoding="utf-8"))
    reviews=json.loads(args.reviews.read_text(encoding="utf-8")) if args.reviews else {}
    args.output.mkdir(parents=True,exist_ok=True)
    totals={}
    for name,lang,d1,d2,f1,f2,f3,f4,samples in rows:
        if args.case and name not in args.case:continue
        lang2="Python" if lang=="JavaScript" else "JavaScript"
        def s(d,fi,fo,pairs,language):
            r=slot(d,[field(*fi,d)],[field(*fo,"Result of: "+d)],[case({fi[0]:x},{fo[0]:y}) for x,y in pairs]);r["required_language"]=language;return r
        req={"requirement":f"Build a {lang} producer and a {lang2} consumer. Producer: {d1}. Consumer: {d2}. The consumer depends on the producer and uses its result as its input.",
             "slots":[s(d1,f1,f2,[(x,y) for x,y,z in samples[:3]],lang),s(d2,f3,f4,[(y,z) for x,y,z in samples[:3]],lang2)],
             "graph_cases":[case({"0":{f1[0]:x}},{"0":{f2[0]:y},"1":{f4[0]:z}}) for x,y,z in samples],"allow_single_runtime":False}
        extra_cases=component_edges.get(name,[[],[]])
        if len(extra_cases)!=len(req["slots"]):raise ValueError("invalid independent component edge inventory")
        for component,extra in zip(req["slots"],extra_cases):
            component["contract_cases"].extend(extra)
        start=time.monotonic()
        with tempfile.TemporaryDirectory(prefix="composer-nine-") as tmp:
            root=Path(tmp);target=root/"target";target.mkdir();output=root/"output"
            (target/"README.md").write_text(req["requirement"],encoding="utf-8")
            req.update(target_root=str(target),output_root=str(output),python_image_id="",node_image_id="",approved_sources=[])
            mode="graph" if args.reviews else "discover"
            print(name,"starting",mode,flush=True)
            try:
                if mode=="graph":
                    if name not in reviews:raise ValueError("exact reviewed approvals and caches not supplied")
                    req.update(**{k:reviews[name][k] for k in ("python_image_id","node_image_id","approved_sources","manifest_provisioning")})
                path=root/"request.json";path.write_text(json.dumps(req),encoding="utf-8")
                proc=subprocess.run([str(args.exe.resolve()),"discover" if mode=="discover" else "construct","qwen2.5:3b-instruct",str(path)],capture_output=True,text=True,encoding="utf-8",errors="replace",timeout=600)
                if proc.returncode:raise ValueError(proc.stderr[-4000:])
                result=json.loads(proc.stdout);proof={"result":result}
                if mode=="discover":
                    assert result["discovery_only"] and not result["execution_authorized"] and not output.exists()
                    record={"status":"discovered","proof":proof}
                else:
                    rt=result["runtime"];assert result["published"] and rt["polyglot_verified"] and rt["runtime_family_count"]==2 and rt["graph_cases_passed"]==5 and rt["all_graph_node_outputs_independently_verified"]
                    assert rt["component_count"]==2 and [c["contract_cases_passed"] for c in rt["graph_evidence"]["components"]]==[len(s["contract_cases"]) for s in req["slots"]]
                    model=json.loads((output/"polyglot-graph-model.json").read_text(encoding="utf-8"))
                    manifests=model["upstream_discovery"]["manifest_provisioning"]
                    assert len(manifests)==2 and all(v["dependency_requirements_inferred_from_static_manifest"] for v in manifests) and any(v["manifest_requirements"] for v in manifests)
                    record={"status":"passed","proof":proof,"model":model}
            except (ValueError,AssertionError,OSError,KeyError,subprocess.TimeoutExpired) as exc:record={"status":"failed","reason":str(exc)[:4000],"output_exists":output.exists()}
        record["elapsed_seconds"]=round(time.monotonic()-start,3);record["fixture_sha256"]=hashlib.sha256(json.dumps([name,lang,d1,d2,f1,f2,f3,f4,samples],sort_keys=True).encode()).hexdigest()
        record["component_contract_sha256"]=hashlib.sha256(json.dumps([s["contract_cases"] for s in req["slots"]],sort_keys=True).encode()).hexdigest()
        (args.output/(name+".json")).write_text(json.dumps(record,indent=2),encoding="utf-8")
        status=record["status"];totals[status]=totals.get(status,0)+1
        (args.output/"summary.json").write_text(json.dumps({"mode":mode,"completed":sum(totals.values()),"totals":totals,"live_applications_verified":totals.get("passed",0)},indent=2),encoding="utf-8")
        print(name,status,flush=True)
    return 0 if totals.get("passed" if args.reviews else "discovered",0)==sum(totals.values()) else 1
if __name__=="__main__":raise SystemExit(main())
