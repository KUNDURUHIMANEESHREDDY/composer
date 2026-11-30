"""Control-plane simulation plus real host gateway execution, no cluster access."""
import importlib.util,json,sys,threading,queue,urllib.request,urllib.error,tempfile
from pathlib import Path

runner,package,oracle_file=map(Path,sys.argv[1:])
spec=importlib.util.spec_from_file_location("oci",runner)
m=importlib.util.module_from_spec(spec);spec.loader.exec_module(m)
proof=m.check_package(package,json.loads(oracle_file.read_bytes()))
oracle=json.loads(oracle_file.read_bytes())
root=package/"bundle"
manifest=json.loads((root/"http-pipeline.json").read_bytes())
# Execute the actual embedded gateway library with generated services.
runtime=m.CONTAINER_RUNTIME.split('\nif __name__=="__main__":',1)[0]
ns={"__name__":"gateway_test"}
exec(compile(runtime,"gateway-runtime","exec"),ns)
with tempfile.TemporaryDirectory() as tmp:
    data=Path(tmp)/"data";data.mkdir()
    token=Path(tmp)/"token";token.write_text("t"*48)
    def session(amount,expected):
        stop=threading.Event();ready=queue.Queue()
        errors=[]
        def run():
            try:ns["gateway"](root,manifest,data,proof["release"],token,0,"127.0.0.1",stop,ready.put)
            except BaseException as e:errors.append(e);ready.put(None)
        t=threading.Thread(target=run);t.start()
        try:
            port=ready.get(timeout=45)
            assert port and not errors,errors
            base=f"http://127.0.0.1:{port}"
            opener=urllib.request.build_opener(urllib.request.ProxyHandler({}))
            def call(path,body=None,auth=None):
                headers={}
                if body is not None:headers["Content-Type"]="application/json"
                if auth is not None:headers["Authorization"]="Bearer "+auth
                req=urllib.request.Request(base+path,data=json.dumps(body).encode() if body is not None else None,headers=headers)
                try:
                    with opener.open(req,timeout=30) as r:return r.status,json.loads(r.read())
                except urllib.error.HTTPError as e:return e.code,json.loads(e.read())
            assert call("/health")== (200,{"status":"ok","release":proof["release"],"healthy_services":2})
            assert call("/execute",{"amount":999})[0]==401
            assert call("/execute",{"amount":999},"wrong")[0]==401
            assert call("/execute",{"amount":amount},"t"*48)==(200,{"units":expected,"result":expected})
        finally:
            stop.set();t.join(45)
            assert not t.is_alive() and not errors,errors
    session(3,15);session(2,22)
    # Secret validation precedes starting any child service.
    token.write_text("short")
    try:ns["gateway"](root,manifest,data,proof["release"],token,0,"127.0.0.1")
    except ValueError as e:assert "token" in str(e)
    else:raise AssertionError("invalid token accepted")
# Fake Kubernetes API: real generated requests/patches, no subprocess calls.
resources={};svc=None;serial=0;fail_endpoint=None;fail_health=None;fail_ack=None;events=[]
prefix=["kubectl","--context","test-context","--namespace","test-ns"]
app="counter";namespace="test-ns"
def image(n):return "registry.example.test/app@sha256:"+n*64
def plan(n):
    return m.production_plan(proof,image(n),namespace,app,"token-secret","storage-class",1)
def response(obj):return m.canonical(obj)
def api(argv,timeout=120,payload=None):
    global svc,serial,fail_ack
    assert argv[:len(prefix)]==prefix,argv
    args=argv[len(prefix):];op=args[0]
    events.append(args[:3])
    if op=="get":
        kind=args[1]
        if kind=="service":return response(svc) if svc else b""
        if kind=="deployment":return response(resources[("Deployment",args[2])])
        if kind=="pods":
            version=args[args.index("-l")+1].split(m.VERSION+"=")[1]
            return response({"items":[{"metadata":{"uid":version},"status":{"conditions":[{"type":"Ready","status":"True"}]}}]})
        if kind=="endpointslices":
            version=svc["spec"]["selector"][m.VERSION]
            return response({"items":[{"endpoints":[{"targetRef":{"uid":"wrong" if version==fail_endpoint else version},"conditions":{"ready":True}}]}]})
    if op=="create":
        obj=json.loads(payload);kind=obj["kind"];name=obj["metadata"]["name"]
        if kind=="Service":
            assert svc is None
            serial+=1;svc=obj;svc["metadata"]["resourceVersion"]=str(serial);svc["spec"]["clusterIP"]="10.0.0.1"
        else:
            assert (kind,name) not in resources
            resources[kind,name]=obj
        return b""
    if op=="patch":
        assert args[1:3]==["service",app]
        patch=json.loads(args[args.index("-p")+1])
        assert patch[0]["value"]==svc["metadata"]["resourceVersion"]
        assert patch[1]["value"]==svc["spec"]["selector"]
        svc["spec"]["selector"]=patch[2]["value"]
        svc["metadata"]["annotations"]=patch[3]["value"]
        serial+=1;svc["metadata"]["resourceVersion"]=str(serial)
        if svc["spec"]["selector"][m.VERSION]==fail_ack:
            fail_ack=None
            raise TimeoutError("simulated lost patch acknowledgement")
        return b""
    if op=="wait" or op=="rollout":return b""
    if op=="logs":
        return response({"container_acceptance_verified":True,"release":proof["release"],"oracle_sha256":proof["oracle_sha256"],
            "health":{"healthy_services":2,"http_cases_passed":2,"http_calls":4}})
    if op=="delete":
        assert args[1]=="job"
        resources.pop(("Job",args[2]));return b""
    if op=="exec":
        version=args[1].split("/",1)[1]
        return response({"status":"unhealthy"} if version==fail_health else
            {"status":"ok","release":proof["release"],"healthy_services":2})
    raise AssertionError(args)
m.command=api;m.time.sleep=lambda _:None
def apply(n):return m.production_apply(prefix,proof,oracle,plan(n),app,namespace,image(n),"oracle-secret")
one=plan("1");two=plan("2");three=plan("3");four=plan("4")
assert apply("1")["active"]==one["version"]
assert svc["spec"]["selector"][m.VERSION]==one["version"]
fail_endpoint=two["version"]
try:apply("2")
except ValueError as e:assert "prior release restored" in str(e),e
else:raise AssertionError("bad endpoints passed")
assert svc["spec"]["selector"][m.VERSION]==one["version"]
fail_endpoint=None
assert apply("3")["previous"]==one["version"]
assert m.production_rollback(prefix,app)["active"]==one["version"]
fail_health=four["version"]
try:apply("4")
except ValueError as e:assert "health mismatch" in str(e),e
else:raise AssertionError("bad health passed")
assert svc["spec"]["selector"][m.VERSION]==one["version"]
assert ("PersistentVolumeClaim",two["version"]) in resources
assert not any(kind=="Job" for kind,_ in resources)
fail_ack=plan("6")["version"]
try:apply("6")
except ValueError as e:assert "prior release restored" in str(e),e
else:raise AssertionError("lost acknowledgement passed")
assert svc["spec"]["selector"][m.VERSION]==one["version"]
svc["metadata"]["labels"][m.MANAGED]="foreign"
try:apply("5")
except ValueError as e:assert "unowned" in str(e)
else:raise AssertionError("foreign service modified")
print(json.dumps({"host_gateway_http":True,"persistent_restart":True,"secret_rejection":True,
    "simulated_rollout":True,"simulated_endpoint_rollback":True,"simulated_health_rejection":True,"simulated_explicit_rollback":True,"foreign_service_refusal":True}))
