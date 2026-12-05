"""Resolve dependencies from a reviewed, verified capsule manifest directory.

Only static runtime declarations are interpreted. Never execute setup.py,
build hooks, npm lifecycle scripts, or a model-generated command. Acquisition
of an independently reviewed local cache is deliberately a separate gate.
"""
import argparse
import hashlib
import importlib.util
import json
from pathlib import Path
import re
import sys
import tomllib

spec=importlib.util.spec_from_file_location("provisioner",Path(__file__).with_name("provision-library-runtime.py"))
p=importlib.util.module_from_spec(spec)
spec.loader.exec_module(p)

def static_requirements(ecosystem,root):
    def read(name):
        path=root/name
        p.require(p.regular(path) and path.stat().st_size<=128*1024,"unsafe or oversized manifest")
        data=path.read_bytes()
        return data,{"path":name,"sha256":hashlib.sha256(data).hexdigest()}
    if ecosystem=="npm":
        raw,evidence=read("package.json")
        m=json.loads(raw)
        p.require(isinstance(m,dict),"invalid package manifest")
        p.require(not any(m.get(k) for k in ("peerDependencies","optionalDependencies","bundledDependencies","bundleDependencies","workspaces","overrides")),
                  "unsupported nonstandard runtime dependency semantics")
        req=m.get("dependencies",{})
    elif ecosystem=="python":
        if (root/"pyproject.toml").exists():
            raw,evidence=read("pyproject.toml")
            document=tomllib.loads(raw.decode("utf-8"))
            project=document.get("project")
            p.require(isinstance(project,dict),"static PEP 621 dependencies required")
            dynamic=project.get("dynamic",[])
            p.require(isinstance(dynamic,list) and "dependencies" not in dynamic,
                      "dynamic project dependencies refused")
            tool=document.get("tool",{})
            p.require(isinstance(tool,dict),"invalid build-tool metadata")
            setuptools=tool.get("setuptools",{})
            p.require(isinstance(setuptools,dict),"invalid setuptools metadata")
            backend_dynamic=setuptools.get("dynamic",{})
            # A backend can reference a dependency file even when project.dependencies
            # looks empty. Such conflicting declarations are not a static closure.
            p.require(isinstance(backend_dynamic,dict) and "dependencies" not in backend_dynamic,
                      "dynamic setuptools dependencies refused")
            lines=project.get("dependencies",[])
        else:
            raw,evidence=read("requirements.txt")
            lines=[line.strip() for line in raw.decode("utf-8").splitlines() if line.strip() and not line.lstrip().startswith("#")]
        p.require(isinstance(lines,list),"invalid Python dependencies")
        req={}
        for line in lines:
            p.require(isinstance(line,str) and p.resolver.PY_REQ.fullmatch(line.strip()),"unsupported Python dependency declaration")
            match=re.match(p.resolver.NAME,line.strip())
            name=match.group()
            key=re.sub(r"[-_.]+","-",name).lower()
            p.require(key not in req,"duplicate normalized dependency")
            req[key]=line.strip()[match.end():]
    else:
        raise ValueError("unsupported ecosystem")
    p.require(isinstance(req,dict),"invalid dependency mapping")
    if req:
        p.resolver.validate(ecosystem,req)
    return req,evidence

def provision_from_manifest(ecosystem,root,cache,base):
    req,evidence=static_requirements(ecosystem,root)
    if req:
        proof=p.provision(ecosystem,req,cache,base)
    else:
        p.require(p.IMAGE.fullmatch(base) and p.docker("image","inspect",base,"--format","{{.Id}}")==base,"immutable base required")
        proof={"runtime_image_id":base,"ecosystem":ecosystem,"installation_exit_code":0,"behavior_verified":False,"no_runtime_dependencies_declared":True}
    proof.update(manifest=evidence,manifest_requirements=req,dependency_requirements_inferred_from_static_manifest=True)
    return proof

def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("ecosystem",choices=["python","npm"])
    parser.add_argument("--manifest-root",type=Path,required=True)
    parser.add_argument("--cache",type=Path,required=True)
    parser.add_argument("--base-image-id",required=True)
    parser.add_argument("--reviewed-local-cache",action="store_true",required=True)
    args=parser.parse_args()
    try:
        print(json.dumps(provision_from_manifest(args.ecosystem,args.manifest_root,args.cache,args.base_image_id),sort_keys=True))
        return 0
    except (ValueError,RuntimeError,OSError,KeyError) as exc:
        print(f"manifest provisioning refused: {exc}",file=sys.stderr)
        return 1
if __name__=="__main__":
    raise SystemExit(main())
