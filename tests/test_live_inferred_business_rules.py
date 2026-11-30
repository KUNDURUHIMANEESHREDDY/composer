"""Held-out natural-language business rules; expectations never sent to the model."""
import json,os,subprocess,sys,tempfile
from pathlib import Path
root=Path(__file__).resolve().parents[1]
infer,compiler=[str(Path(x).resolve()) for x in sys.argv[1:3]]
model=sys.argv[3]
fixtures=[
 ("metering","Build a CRUD application for water meters. Table meters contains integer id, integer reading, and integer limit_value. Reading must be nonnegative and must not exceed limit_value. No other features.",
 "meters",{"id":1,"reading":2,"limit_value":10},{"id":1,"reading":5,"limit_value":10},
 [{"id":1,"reading":-1,"limit_value":10},{"id":1,"reading":11,"limit_value":10}]),
 ("training","Build a CRUD application for training sessions. Table sessions contains integer id, integer capacity, and integer attendees. Capacity must be greater than zero. Attendees must be nonnegative and cannot exceed capacity. No other features.",
 "sessions",{"id":1,"capacity":8,"attendees":2},{"id":1,"capacity":8,"attendees":8},
 [{"id":1,"capacity":0,"attendees":0},{"id":1,"capacity":8,"attendees":-1},{"id":1,"capacity":8,"attendees":9}])
]
passed=0
for name,req,table,initial,updated,invalid in fixtures:
    with tempfile.TemporaryDirectory(prefix="composer-rule-inference-") as tmp:
        work=Path(tmp);rp=work/"requirement.txt";rp.write_text(req,encoding="utf-8")
        run=subprocess.run([infer,model,str(rp)],capture_output=True,text=True,timeout=240)
        if run.returncode:
            print(name+": inference rejected: "+run.stderr[-600:],flush=True);continue
        try:
            result=json.loads(run.stdout);m=result["model"]
            assert set(m["schema"]["tables"])=={table},"table mismatch"
            assert set(m["schema"]["tables"][table]["columns"])==set(initial),"column mismatch"
            assert m.get("row_rules",{}).get(table),"no inferred business rules"
            def case(op,body,response,status=200):
                return {"path":f"/api/{table}/{op}","request":body,"status":status,"response":response}
            cases=[case("create",initial,initial),case("read",{"id":1},initial)]
            for row in invalid:
                cases.extend([case("update",row,{"error":"constraint rejected"},409),case("read",{"id":1},initial)])
                cases.append(case("create",{**row,"id":2},{"error":"constraint rejected"},409))
            cases.extend([case("update",updated,updated),case("remove",{"id":1},{"id":1,"deleted":True}),case("create",updated,updated)])
            mp=work/"model.json";mp.write_text(json.dumps(m),encoding="utf-8")
            op=work/"oracle.json";op.write_text(json.dumps({"cases":cases,"expected_rows":{table:[updated]}}),encoding="utf-8")
            dest=work/"published"
            proof=subprocess.run([sys.executable,str(root/"scripts/publish_relational.py"),compiler,str(mp),str(op),str(dest)],capture_output=True,text=True,timeout=90)
            assert proof.returncode==0,proof.stderr[-1000:]
            assert (dest/"composer-relational-evidence.json").is_file()
            print(json.dumps({"domain":name,"passed":True,"rules":m["row_rules"],"cases":len(cases)}),flush=True);passed+=1
        except (AssertionError,KeyError,ValueError) as e:
            print(name+": failed: "+str(e),flush=True)
print(f"Live business-rule inference {passed}/{len(fixtures)}",flush=True)
raise SystemExit(0 if passed==len(fixtures) else 1)
