"""Held-out graph acceptance, independently defined topology; no oracle in prompt."""
import json,pathlib,shutil,subprocess,sys,tempfile
CASES=[
 ("ceramics","Build a ceramics workshop scheduling application. A kiln registry stores available kilns. A firing scheduler depends on the kiln registry. A glaze compatibility service depends on the kiln registry. A firing approval service depends on the firing scheduler. Firing approval depends on glaze compatibility.",
  ("kiln-registry","firing-scheduler","glaze-compatibility","firing-approval"),
  [("firing-scheduler","kiln-registry"),("glaze-compatibility","kiln-registry"),("firing-approval","firing-scheduler"),("firing-approval","glaze-compatibility")]),
 ("seedbank","Build a seed bank application with an accession catalog, a germination monitor, a distribution planner, and a viability report. The germination monitor reads accession data from the catalog. The distribution planner reads the catalog and germination results. The viability report combines catalog records with germination results.",
  ("catalog","germination","distribution","viability"),
  [("germination","catalog"),("distribution","catalog"),("distribution","germination"),("viability","catalog"),("viability","germination")]),
 ("acoustic","Build an acoustic field survey application with a recording catalog, a species classifier, a site registry, and a survey report. The classifier consumes cataloged recordings. The report combines classified species observations with site registry entries.",
  ("recording","classifier","site","report"),
  [("classifier","recording"),("report","classifier"),("report","site")]),
]
def verify(plan, expected, edges):
    nodes=[n for n in plan["subsystems"] if n["id"].startswith("inferred-")]
    assert len(nodes)==len(expected),[n["id"] for n in nodes]
    mapped={}
    for term in expected:
        found=[n for n in nodes if term in n["id"]]
        assert len(found)==1,(term,[n["id"] for n in nodes])
        mapped[term]=found[0]
    assert len({n["id"] for n in mapped.values()})==len(expected)
    for child,parent in edges:
        assert mapped[parent]["id"] in mapped[child]["depends_on"],(child,parent,nodes)
    decisions={d["id"]:d for d in plan["decisions"]}
    wave={}
    for w in plan["execution_waves"]:
        for id in w["decision_ids"]:
            assert id not in wave
            wave[id]=w["index"]
    assert set(wave)==set(decisions)
    for d in decisions.values():
        assert d["status"]=="planned"
        assert all(wave[p]<wave[d["id"]] for p in d["dependencies"])
    for n in nodes:
        acceptance=n["id"]+"-acceptance"
        assert "security-acceptance" in decisions[acceptance]["dependencies"]
        assert acceptance in decisions["testing-acceptance"]["dependencies"]
    return {"nodes":[n["id"] for n in nodes],"edges_verified":len(edges),"decisions":len(decisions),"waves":len(plan["execution_waves"]),"executed":False}
def main():
    binary=pathlib.Path(sys.argv[1]).resolve(strict=True)
    passed=0
    with tempfile.TemporaryDirectory(prefix="composer-graph-acceptance-") as tmp:
        root=pathlib.Path(tmp); exe=root/binary.name; shutil.copy2(binary,exe)
        for name,requirement,expected,edges in CASES:
            p=root/"requirement.txt"; p.write_text(requirement,encoding="utf-8")
            try:
                r=subprocess.run([str(exe),sys.argv[2],str(p)],capture_output=True,text=True,timeout=240)
                if r.returncode: raise RuntimeError(r.stderr.strip())
                result=verify(json.loads(r.stdout),expected,edges)
                passed+=1
                print(json.dumps(dict(case=name,passed=True,**result)),flush=True)
            except Exception as e:
                print(json.dumps(dict(case=name,passed=False,error=str(e))),flush=True)
    print(f"GRAPH ACCEPTANCE {passed}/{len(CASES)}",flush=True)
    return int(passed!=len(CASES))
if __name__=="__main__": raise SystemExit(main())
