"""Bounded metadata-only review of exact public release pins.

No archive extraction, package installation, subprocesses, imports of candidate
code, or execution authorization. A matching archive does not prove behavior.
"""
import base64
import concurrent.futures
import hashlib
import gzip
import io
import json
import pathlib
import re
import sys
import tarfile
import time
import urllib.parse
import urllib.request
import unittest

MAX_ARCHIVE = 2 * 1024 * 1024
MAX_MEMBER = 256 * 1024
MAX_TOTAL = 4 * 1024 * 1024
MAX_FILES = 96
REPO = re.compile(r"https://github\.com/([A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+)\.git")
PIN = re.compile(r"[0-9a-f]{40}")
PATH = re.compile(r"[A-Za-z0-9_.-]+(?:/[A-Za-z0-9_.-]+)*")
RELEASE = re.compile(r"(npm|PyPI) ((?:@[a-z0-9_.-]+/)?[a-z0-9_.-]+)@([A-Za-z0-9.+-]{1,64}) \(release source pin; archive equivalence unverified\):")

def digest(raw):
    return hashlib.sha256(raw).hexdigest()

def safe_path(path):
    if not isinstance(path,str) or not PATH.fullmatch(path):return False
    for part in path.split("/"):
        stem=part.split(".",1)[0].lower()
        if part in (".","..") or part.endswith(".") or stem in ("con","prn","aux","nul") or re.fullmatch(r"(?:com|lpt)[1-9]",stem):return False
    return True

def fetch(url, host, limit, deadline):
    left = deadline - time.monotonic()
    if left <= 0:
        raise TimeoutError("audit deadline")
    parsed = urllib.parse.urlparse(url)
    if parsed.scheme != "https" or parsed.netloc != host or parsed.username:
        raise ValueError("unexpected URL")
    request = urllib.request.Request(url, headers={"User-Agent": "Composer-static-review"})
    class NoRedirect(urllib.request.HTTPRedirectHandler):
        def redirect_request(self, req, fp, code, msg, headers, newurl):
            raise ValueError("redirect refused")
    with urllib.request.build_opener(NoRedirect()).open(request, timeout=min(5,left)) as response:
        actual = urllib.parse.urlparse(response.geturl())
        if actual.scheme != "https" or actual.netloc != host:
            raise ValueError("unexpected redirect")
        raw = response.read(limit + 1)
    if len(raw) > limit:
        raise ValueError("response byte bound")
    return raw

def archive_members(raw, npm):
    """Inspect regular files only, without extraction or following links."""
    files, seen, total, roots = {}, set(), 0, set()
    with gzip.GzipFile(fileobj=io.BytesIO(raw)) as gz:
        expanded=gz.read(MAX_TOTAL+512*1024+1)
    if len(expanded)>MAX_TOTAL+512*1024:
        raise ValueError("archive expansion bound")
    with tarfile.open(fileobj=io.BytesIO(expanded), mode="r:") as tf:
        for index, member in enumerate(tf):
            if index>=MAX_FILES*2:
                raise ValueError("archive header bound")
            name = member.name.rstrip("/")
            if not safe_path(name):
                raise ValueError("unsafe member path")
            root, sep, rel = name.partition("/")
            roots.add(root)
            if len(roots) > 1 or (npm and root != "package"):
                raise ValueError("unexpected archive root")
            if member.isdir():
                continue
            if not sep or not member.isfile() or rel.lower() in seen:
                raise ValueError("nonregular or duplicate archive member")
            seen.add(rel.lower())
            total += member.size
            if len(seen) > MAX_FILES or member.size > MAX_MEMBER or total > MAX_TOTAL:
                raise ValueError("archive expansion bound")
            data = tf.extractfile(member).read(MAX_MEMBER+1)
            if len(data) != member.size:
                raise ValueError("archive size mismatch")
            files[rel] = data
    if not files:
        raise ValueError("empty archive")
    return files

def compare_members(files, retrieve, retain=None):
    rows=[]
    for path, raw in sorted(files.items()):
        row={"path":path,"archive_sha256":digest(raw),"same_bytes":False}
        try:
            source=retrieve(path)
            row.update(pinned_sha256=digest(source),same_bytes=raw==source)
            if retain is not None:
                row["pinned_evidence"]=retain("pinned-member.bin",source)
        except Exception as error:
            row["blocker"]=type(error).__name__
        rows.append(row)
    return rows

def manifest_dependencies(raw):
    m=json.loads(raw)
    if not isinstance(m,dict):raise ValueError("invalid manifest")
    groups={}
    for key in ("dependencies","optionalDependencies","peerDependencies","bundledDependencies","bundleDependencies"):
        value=m.get(key,{})
        if key in ("bundledDependencies","bundleDependencies"):
            if not isinstance(value,(dict,list,bool)):raise ValueError("invalid bundled dependency declaration")
        elif not isinstance(value,dict) or any(not isinstance(n,str) or not isinstance(v,str) for n,v in value.items()):
            raise ValueError("invalid dependency declaration")
        if value:
            groups[key]=value
    return groups

def locked_version_satisfies(version, spec):
    # Strict subset of semver: exact, caret and tilde stable triples only.
    # Unsupported aliases, prereleases, wildcards, unions, URLs and tags
    # remain blocked, not guessed.
    match=re.fullmatch(r"([~^]?)([0-9]+)\.([0-9]+)\.([0-9]+)",spec) if isinstance(spec,str) else None
    if not match or not re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+",version):
        return version==spec and bool(re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+(?:-[A-Za-z0-9.-]+)?",version))
    op,*parts=match.groups()
    lower=tuple(map(int,parts)); actual=tuple(map(int,version.split(".")))
    if not op:return actual==lower
    major,minor,patch=lower
    upper=(major,minor+1,0) if op=="~" else ((major+1,0,0) if major else ((0,minor+1,0) if minor else (0,0,patch+1)))
    return lower<=actual<upper

def exact_npm_lock_plan(manifest, lock):
    """Fail closed for unsupported npm lock structures/ranges/peers.
    This is an archive verification plan, not execution/security approval.
    """
    if lock.get("lockfileVersion") not in (2,3):
        raise ValueError("unsupported npm lock format")
    packages=lock.get("packages")
    if not isinstance(packages,dict) or len(packages)>33 or "" not in packages:
        raise ValueError("lock package bound or root absent")
    for field in ("name","version"):
        expected=manifest.get(field)
        if expected is not None and (packages[""].get(field)!=expected or lock.get(field,expected)!=expected):
            raise ValueError("lock root identity mismatch")
    if manifest_dependencies(json.dumps(manifest).encode())!=manifest_dependencies(json.dumps(packages[""]).encode()):
        raise ValueError("lock root dependency mismatch")
    plan={}
    pkg=r"(?:@[a-z0-9_.-]+/)?[a-z0-9_.-]+"
    def package_name(key):
        return key.rsplit("/node_modules/",1)[-1]
    for path, record in packages.items():
        if not isinstance(record,dict):raise ValueError("invalid lock record")
        if not path or record.get("dev"):
            continue
        # Bounded node_modules nesting with canonical package paths.
        # Workspace links, bundles and non-registry identities remain blocked.
        match=re.fullmatch(r"node_modules/("+pkg+r"(?:/node_modules/"+pkg+r"){0,4})",path)
        if not match or record.get("link") or record.get("inBundle"):
            raise ValueError("unsupported lock layout")
        name=match.group(1)
        if not all(part not in (".","..") for part in name.split("/")):raise ValueError("unsafe lock path")
        if record.get("name") not in (None,package_name(name)):raise ValueError("lock package name mismatch")
        version=record.get("version","")
        integrity=record.get("integrity","")
        if not re.fullmatch(r"\d+\.\d+\.\d+(?:-[A-Za-z0-9.-]+)?",version) or not re.fullmatch(r"sha512-[A-Za-z0-9+/]{86}==",integrity):
            raise ValueError("missing exact lock identity")
        if record.get("hasInstallScript"):
            raise ValueError("install lifecycle script")
        plan[name]=record
    def resolve(parent,dep):
        if not re.fullmatch(pkg,dep):raise ValueError("invalid package name")
        levels=parent.split("/node_modules/") if parent else []
        for depth in range(len(levels),0,-1):
            path="/node_modules/".join(levels[:depth])+"/node_modules/"+dep
            if path in plan:return path
        return dep if dep in plan else None
    edges={}
    for key,record in [("",manifest),*plan.items()]:
        manifest_dependencies(json.dumps(record).encode())
        if any(record.get(k) for k in ("optionalDependencies","peerDependencies","bundledDependencies","bundleDependencies","os","cpu","libc")):
            raise ValueError("unsupported conditional or bundled dependency")
        children=[]
        for name,version in record.get("dependencies",{}).items():
            target=resolve(key,name)
            if target is None or not locked_version_satisfies(plan[target]["version"],version):
                raise ValueError("unverified exact dependency edge")
            children.append(target)
        edges[key]=children
    # Every locked production package must be reachable from root, with
    # each dependency resolved by nearest-ancestor Node package lookup.
    reachable=set()
    pending=list(edges[""])
    while pending:
        name=pending.pop()
        if name in reachable:continue
        reachable.add(name)
        pending.extend(edges[name])
    if reachable!=set(plan):raise ValueError("unreachable production lock records")
    return plan

def review_exact_npm_closure(manifest, lock, deadline, keep):
    plan=exact_npm_lock_plan(manifest,lock)
    rows=[]
    for lock_path,record in sorted(plan.items()):
        name=lock_path.rsplit("/node_modules/",1)[-1]
        version=record["version"]
        raw=fetch(f"https://registry.npmjs.org/{urllib.parse.quote(name,safe='')}/{version}","registry.npmjs.org",MAX_MEMBER,deadline)
        meta=json.loads(raw)
        if meta.get("name")!=name or meta.get("version")!=version:
            raise ValueError("dependency registry identity mismatch")
        url=meta["dist"]["tarball"]
        expected_path=f"/{name}/-/{name.split('/')[-1]}-{version}.tgz"
        if urllib.parse.urlparse(url).path!=expected_path or url!=record.get("resolved") or meta["dist"]["integrity"]!=record["integrity"]:
            raise ValueError("dependency archive identity mismatch")
        archive=fetch(url,"registry.npmjs.org",MAX_ARCHIVE,deadline)
        if "sha512-"+base64.b64encode(hashlib.sha512(archive).digest()).decode()!=record["integrity"]:
            raise ValueError("dependency archive digest mismatch")
        files=archive_members(archive,True)
        published=json.loads(files["package.json"])
        if published.get("name")!=name or published.get("version")!=version or manifest_dependencies(files["package.json"])!=manifest_dependencies(json.dumps(record).encode()):
            raise ValueError("published dependency graph mismatch")
        security=package_security_observations(published,files)
        if security["static_blockers"]:
            raise ValueError("dependency static security blockers: "+",".join(security["static_blockers"]))
        license_paths=[p for p in files if p.lower() in ("license","license.md","license.txt","copying")]
        if len(license_paths)!=1 or not published.get("license"):
            raise ValueError("dependency license evidence missing or ambiguous")
        rows.append({"name":name,"lock_path":lock_path,"version":version,"security_observations":security,"archive":keep("dependency.tgz",archive),"metadata":keep("dependency.json",raw),"license_declared":published.get("license"),"license_evidence":keep("dependency-license.bin",files[license_paths[0]]),"advisory_review_complete":False})
    return {"status":"exact_registry_archive_graph_verified","dependencies":rows,"full_dependency_closure_verified":False,"limitations":"Archive graph only; local imports, advisories, notices and source equivalence remain separate."}

def package_security_observations(manifest, files):
    # Fail closed: observations are inputs to independent review, not a
    # security verdict. Detect lifecycle hooks and native executable forms
    # from the exact archive inventory, without importing its code.
    blockers=[]
    scripts=manifest.get("scripts",{})
    if not isinstance(scripts,dict) or any(k in scripts for k in ("preinstall","install","postinstall","prepare")):
        blockers.append("lifecycle_execution_review")
    if any(p.lower().endswith((".node",".dll",".so",".dylib",".exe",".wasm")) for p in files):
        blockers.append("native_or_executable_member_review")
    if any(manifest.get(k) for k in ("optionalDependencies","peerDependencies","bundledDependencies","bundleDependencies")):
        blockers.append("conditional_dependency_review")
    if manifest.get("bin") or manifest.get("os") or manifest.get("cpu") or manifest.get("libc"):
        blockers.append("executable_or_platform_conditional_review")
    # Published entrypoints must be actual regular archive members. Complex
    # conditional exports remain review-only; no implicit resolution guesses.
    for field in ("main","module"):
        if field in manifest:
            target=manifest[field]
            if not isinstance(target,str) or not safe_path(target.removeprefix("./")):
                blockers.append("unsafe_declared_entrypoint")
            else:
                target=target.removeprefix("./")
                if not any(x in files for x in (target,target+".js",target+"/index.js")):
                    blockers.append("missing_declared_entrypoint")
    if isinstance(manifest.get("exports"),dict):
        blockers.append("conditional_export_review")
    return {"static_blockers":sorted(set(blockers)),"full_source_review_complete":False,
            "advisory_review_complete":False,"security_qualified":False}

def audit(candidate, directory, deadline):
    repo=REPO.fullmatch(candidate["repository"])
    pin=candidate["commit"]
    entry=candidate["entrypoint"]
    if not repo or not PIN.fullmatch(pin) or not safe_path(entry):
        raise ValueError("unsafe candidate identity")
    repo=repo.group(1)
    if not safe_path(repo):
        raise ValueError("unsafe repository")
    row={"repository":candidate["repository"],"commit":pin,"entrypoint":entry,"slot":candidate["slot"],
         "qualified":False,"archive_equivalence_verified":False,"full_dependency_closure_verified":False,"security_qualified":False}
    if candidate.get("release_hint_inherited_from_identical_pin"):
        row["release_hint_inherited_from_identical_pin"]=True
    def keep(label, raw):
        dest=directory/(digest(raw)+"-"+label)
        if not dest.exists():
            try:
                with dest.open("xb") as f:f.write(raw)
            except FileExistsError:
                pass
        if dest.read_bytes()!=raw:
            raise ValueError("retained evidence mismatch")
        return {"file":dest.name,"sha256":digest(raw),"bytes":len(raw)}
    def source(path):
        if not safe_path(path):raise ValueError("unsafe source path")
        return fetch(f"https://raw.githubusercontent.com/{repo}/{pin}/{path}","raw.githubusercontent.com",MAX_MEMBER,deadline)
    try:
        row["entrypoint_evidence"]=keep("source.bin",source(entry))
        for path in ("LICENSE","LICENSE.md","LICENSE.txt","license","COPYING"):
            try:
                row["license_evidence"]=dict(keep("license.bin",source(path)),path=path)
                break
            except Exception:
                continue
        manifest="package.json" if candidate["language"]=="JavaScript" else "pyproject.toml"
        try:
            manifest_raw=source(manifest)
            row["manifest"]=keep("manifest.bin",manifest_raw)
            if manifest=="package.json":
                row["runtime_dependency_declarations"]=manifest_dependencies(manifest_raw)
                try:
                    root=json.loads(manifest_raw)
                    if row["runtime_dependency_declarations"]:
                        lock=source("package-lock.json")
                        row["lockfile"]=keep("package-lock.json",lock)
                        lock_data=json.loads(lock)
                        plan=exact_npm_lock_plan(root,lock_data)
                        row["dependency_lock_observation"]={"status":"exact_reachable_lock_plan","lock_sha256":digest(lock),"manifest_sha256":digest(manifest_raw),"packages":[{"lock_path":path,"version":rec["version"],"integrity":rec["integrity"]} for path,rec in sorted(plan.items())],"archive_review_complete":False,"security_qualified":False}
                        row["dependency_archive_graph"]=review_exact_npm_closure(root,lock_data,deadline,keep)
                    else:
                        row["dependency_archive_graph"]={"status":"no_declared_runtime_dependencies","dependencies":[],"full_dependency_closure_verified":False}
                except Exception as error:
                    row["dependency_archive_graph"]={"status":"blocked","reason":type(error).__name__+":"+str(error),"full_dependency_closure_verified":False}

            else:
                import tomllib
                project=tomllib.loads(manifest_raw.decode("utf8")).get("project",{})
                row["runtime_dependency_declarations"]={"dependencies":project.get("dependencies",[]),"dynamic":project.get("dynamic",[])}
        except Exception as error:
            row["manifest_blocker"]=type(error).__name__
        release=RELEASE.match(candidate.get("description",""))
        if not release:
            row["archive_blocker"]="no exact registry release identity"
            return row
        ecosystem,name,version=release.groups()
        if ecosystem=="npm":
            key=urllib.parse.quote(name,safe="")
            raw=fetch(f"https://registry.npmjs.org/{key}/{version}","registry.npmjs.org",MAX_MEMBER,deadline)
            m=json.loads(raw)
            if m.get("name")!=name or m.get("version")!=version:
                raise ValueError("registry identity mismatch")
            url=m["dist"]["tarball"]
            urlpath=urllib.parse.urlparse(url).path
            if urlpath!=f"/{name}/-/{name.split('/')[-1]}-{version}.tgz":
                raise ValueError("unexpected npm archive path")
            archive=fetch(url,"registry.npmjs.org",MAX_ARCHIVE,deadline)
            if "sha512-"+base64.b64encode(hashlib.sha512(archive).digest()).decode()!=m["dist"]["integrity"]:
                raise ValueError("registry integrity mismatch")
            pin_matches=m.get("gitHead")==pin
            row["registry_git_head_matches"]=pin_matches
            row["registry_license_matches"]=m.get("license")==candidate["declared_license"]
        else:
            raw=fetch(f"https://pypi.org/pypi/{name}/{version}/json","pypi.org",MAX_MEMBER,deadline)
            m=json.loads(raw)
            if m["info"]["name"].lower().replace("_","-")!=name.lower().replace("_","-") or m["info"]["version"]!=version:
                raise ValueError("PyPI release mismatch")
            sdists=[x for x in m["urls"] if x.get("packagetype")=="sdist" and x["filename"].endswith(".tar.gz")]
            if len(sdists)!=1:raise ValueError("unique source archive unavailable")
            archive=fetch(sdists[0]["url"],"files.pythonhosted.org",MAX_ARCHIVE,deadline)
            if digest(archive)!=sdists[0]["digests"]["sha256"]:raise ValueError("registry digest mismatch")
            # PyPI metadata has no gitHead binding. A tag hint cannot establish it.
            pin_matches=False
            row["registry_git_head_matches"]=False
        row["registry_metadata"]=keep("registry.json",raw)
        row["archive"]=keep("release.tgz",archive)
        row["registry_archive_integrity_verified"]=True
        members=archive_members(archive,ecosystem=="npm")
        compared=compare_members(members,source,keep)
        row["archive_member_comparisons"]=compared
        row["archive_equivalence_verified"]=pin_matches and all(x["same_bytes"] for x in compared) and entry in members
        if ecosystem=="npm" and "package.json" in members:
            published=json.loads(members["package.json"])
            row["published_dependency_declarations"]=manifest_dependencies(members["package.json"])
            row["security_observations"]=package_security_observations(published,members)
            row["manifest_equivalence_verified"]=bool(row.get("manifest")) and digest(members["package.json"])==row["manifest"]["sha256"]
            if not row["manifest_equivalence_verified"]:
                row["archive_equivalence_verified"]=False
    except Exception as error:
        row["blocker"]=type(error).__name__+":"+str(error)
    return row

class Tests(unittest.TestCase):
    def make(self, rows):
        f=io.BytesIO()
        with tarfile.open(fileobj=f,mode="w:gz") as t:
            for name,raw in rows:
                member=tarfile.TarInfo(name);member.size=len(raw);t.addfile(member,io.BytesIO(raw))
        return f.getvalue()
    def test_retained_member_bytes_and_security_gate(self):
        kept={}
        def retain(label,raw):
            key=digest(raw)
            kept[key]=raw
            return {"sha256":key}
        files=archive_members(self.make([("package/index.js",b"first-party fixture")]),True)
        rows=compare_members(files,lambda _:b"first-party fixture",retain)
        self.assertEqual(kept[rows[0]["pinned_evidence"]["sha256"]],files["index.js"])
        self.assertTrue(rows[0]["same_bytes"])
        clean=package_security_observations({},files)
        self.assertFalse(clean["security_qualified"])
        findings=package_security_observations({"scripts":{"install":"fixture"}},{"native.node":b"fixture"})
        self.assertEqual(len(findings["static_blockers"]),2)
        self.assertFalse(findings["security_qualified"])

    def test_bounded_version_ranges_and_reachable_closure(self):
        for v,spec,want in [("1.2.3","^1.2.0",True),("2.0.0","^1.2.0",False),("0.2.9","^0.2.3",True),("0.3.0","^0.2.3",False),("0.0.4","^0.0.3",False),("1.3.0","~1.2.3",False),("1.2.4","~1.2.3",True),("1.2.3","latest",False)]:
            self.assertEqual(locked_version_satisfies(v,spec),want)
        root={"dependencies":{"a":"^1.0.0"}}
        record={"version":"1.1.0","integrity":"sha512-"+base64.b64encode(bytes(64)).decode(),"dependencies":{"b":"~1.0.0"}}
        child={"version":"1.0.1","integrity":record["integrity"]}
        lock={"lockfileVersion":3,"packages":{"":root,"node_modules/a":record,"node_modules/b":child}}
        self.assertEqual(set(exact_npm_lock_plan(root,lock)),{"a","b"})
        lock["packages"]["node_modules/unused"]=child
        with self.assertRaises(ValueError):exact_npm_lock_plan(root,lock)
        del lock["packages"]["node_modules/unused"]
        del lock["packages"]["node_modules/b"]
        with self.assertRaises(ValueError):exact_npm_lock_plan(root,lock)

    def test_archive_identity_requires_exact_bytes(self):
        files=archive_members(self.make([("package/index.js",b"first-party fixture")]),True)
        self.assertTrue(compare_members(files,lambda _:b"first-party fixture")[0]["same_bytes"])
        self.assertFalse(compare_members(files,lambda _:b"different")[0]["same_bytes"])
    def test_unsafe_paths_and_duplicate_members_are_refused(self):
        for rows in [[("package/../outside",b"x")],[("package/a.js",b"x"),("package/A.js",b"y")]]:
            with self.assertRaises(ValueError):archive_members(self.make(rows),True)
    def test_lock_root_identity_must_match_declared_manifest(self):
        root={"name":"fixture","version":"1.0.0","dependencies":{}}
        lock={"lockfileVersion":3,"name":"fixture","version":"1.0.0","packages":{"":dict(root)}}
        self.assertEqual(exact_npm_lock_plan(root,lock),{})
        lock["packages"][""]["name"]="another"
        with self.assertRaisesRegex(ValueError,"root identity"):exact_npm_lock_plan(root,lock)
        lock["packages"][""]=dict(root)
        lock["version"]="2.0.0"
        with self.assertRaisesRegex(ValueError,"root identity"):exact_npm_lock_plan(root,lock)

    def test_exact_lock_rejects_unproven_edges(self):
        root={"dependencies":{"sample":"1.0.0"}}
        record={"version":"1.0.0","integrity":"sha512-"+base64.b64encode(bytes(64)).decode()}
        lock={"lockfileVersion":3,"packages":{"":root,"node_modules/sample":record}}
        self.assertEqual(set(exact_npm_lock_plan(root,lock)),{"sample"})
        root["dependencies"]["sample"]="^2.0.0"
        with self.assertRaises(ValueError):exact_npm_lock_plan(root,lock)
        root["dependencies"]["sample"]="^1.0.0"
        self.assertEqual(set(exact_npm_lock_plan(root,lock)),{"sample"})
    def test_nested_exact_lock_resolution_and_nearest_dependency(self):
        integrity="sha512-"+base64.b64encode(bytes(64)).decode()
        rec=lambda version,**kw:dict(version=version,integrity=integrity,**kw)
        root={"dependencies":{"a":"1.0.0","b":"2.0.0"}}
        packages={"":root,"node_modules/a":rec("1.0.0",dependencies={"b":"1.0.0"}),"node_modules/b":rec("2.0.0"),"node_modules/a/node_modules/b":rec("1.0.0")}
        lock={"lockfileVersion":3,"packages":packages}
        self.assertEqual(set(exact_npm_lock_plan(root,lock)),{"a","b","a/node_modules/b"})
        del packages["node_modules/a/node_modules/b"]
        with self.assertRaises(ValueError):exact_npm_lock_plan(root,lock)

    def test_archive_security_requires_real_entrypoint_and_never_promotes(self):
        findings=package_security_observations({"main":"missing.js","bin":{"tool":"index.js"}},{"index.js":b"fixture"})
        self.assertIn("missing_declared_entrypoint",findings["static_blockers"])
        self.assertIn("executable_or_platform_conditional_review",findings["static_blockers"])
        self.assertFalse(findings["security_qualified"])
        self.assertFalse(safe_path("package/CON.txt"))
        with self.assertRaises(ValueError):manifest_dependencies(b'{"dependencies":["a"]}')

    def test_lock_rejects_nested_or_conditional_dependencies(self):
        root={"optionalDependencies":{"sample":"1.0.0"}}
        with self.assertRaises(ValueError):exact_npm_lock_plan(root,{"lockfileVersion":3,"packages":{"":root}})
    def test_cross_slot_release_hint_requires_exact_identity(self):
        first={"repository":"https://github.com/example/library.git","commit":"a"*40,"language":"JavaScript","entrypoint":"index.js","declared_license":"MIT","slot":0,"description":"npm library@1.0.0 (release source pin; archive equivalence unverified): fixture"}
        second=dict(first,slot=1,description="repository only")
        different=dict(second,commit="b"*40)
        rows=inherit_exact_release_hints([first,second,different])
        self.assertEqual(rows[1]["description"],first["description"])
        self.assertTrue(rows[1]["release_hint_inherited_from_identical_pin"])
        self.assertEqual(rows[2]["description"],different["description"])
        conflict=dict(first,description=first["description"].replace("1.0.0","2.0.0"))
        self.assertEqual(inherit_exact_release_hints([first,second,conflict])[1]["description"],second["description"])
    def test_optional_dependencies_are_not_ignored(self):
        self.assertEqual(manifest_dependencies(b'{"dependencies":{},"optionalDependencies":{"sample":"1.0.0"}}'),{"optionalDependencies":{"sample":"1.0.0"}})

def inherit_exact_release_hints(candidates):
    """Carry only an unambiguous release hint from an identical pinned source.
    It remains a hint; audit still checks registry identity, hash and members.
    """
    def identity(c):
        return (c["repository"].lower(), c["commit"].lower(), c["language"], c["entrypoint"], c["declared_license"])
    hints={}
    for c in candidates:
        release=RELEASE.match(c.get("description",""))
        if release:
            hints.setdefault(identity(c),{})[release.groups()]=c["description"]
    result=[]
    for c in candidates:
        row=dict(c)
        options=hints.get(identity(c),{})
        if not RELEASE.match(c.get("description","")) and len(options)==1:
            row["description"]=next(iter(options.values()))
            row["release_hint_inherited_from_identical_pin"]=True
        result.append(row)
    return result

def main():
    report=pathlib.Path(sys.argv[1]);out=pathlib.Path(sys.argv[2]);out.mkdir(exist_ok=False)
    data=json.loads(report.read_bytes())
    if not data.get("discovery_only") or data.get("execution_authorized") or data.get("behavior_verified"):raise ValueError("not metadata-only report")
    candidates=[dict(c,slot=s["slot"]) for s in data["slots"] for c in s["candidates"]]
    if len(candidates)>60:raise ValueError("candidate audit bound")
    candidates=inherit_exact_release_hints(candidates)
    deadline=time.monotonic()+120
    rows=[]
    with concurrent.futures.ThreadPoolExecutor(max_workers=4) as ex:
        for future in concurrent.futures.as_completed([ex.submit(audit,c,out,deadline) for c in candidates]):
            rows.append(future.result())
    result={"report_sha256":digest(report.read_bytes()),"rows":rows,"qualified_components":0,"candidate_code_executed":False,"limitations":"Static archive/source/manifest evidence; full transitive closure, behavioral and advisory qualification require independent review."}
    with (out/"review.json").open("x",encoding="utf8") as f:json.dump(result,f,indent=2)
    print("audited",len(rows),"archive_equivalence",sum(r["archive_equivalence_verified"] for r in rows))
if __name__=="__main__":
    if sys.argv[1:]==["--self-test"]:unittest.main(argv=[sys.argv[0]])
    else:main()
