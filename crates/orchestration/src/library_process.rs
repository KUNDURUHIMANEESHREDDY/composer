//! Deterministic scalar library bridge. Model chooses only enumerated callable
//! identifiers and argument permutations; it never supplies executable code.
use crate::{CompositionModel, ReviewedProcessInterface};
use composer_integration::{ApiScalar, PolyglotComponent, PolyglotContractCase, verify_capsule};
use composer_intelligence::{CapsuleFile, SourceLanguage};
use serde::Deserialize;
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{collections::BTreeSet, fs, path::Path};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Choice {
    candidate_id: Option<String>,
}
fn ident(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && s.as_bytes()[0].is_ascii_alphabetic()
        && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        && !matches!(s, "constructor" | "prototype")
}
fn hash(b: &[u8]) -> String {
    format!("{:x}", Sha256::digest(b))
}
fn kind(k: ApiScalar) -> &'static str {
    match k {
        ApiScalar::Integer => "integer",
        ApiScalar::Boolean => "boolean",
        ApiScalar::Text => "text",
    }
}
fn render(
    language: SourceLanguage,
    entry: &str,
    symbol: &str,
    fields: &[(String, ApiScalar)],
    output: &(String, ApiScalar),
) -> Result<String, String> {
    let ext = match language {
        SourceLanguage::Python => ".py",
        SourceLanguage::JavaScript => ".js",
        _ => return Err("unsupported library language".into()),
    };
    let valid_path = entry.strip_suffix(ext).is_some_and(|name| {
        let parts = name.split('/').collect::<Vec<_>>();
        (parts.len() == 1 || (language == SourceLanguage::Python && parts.len() == 2))
            && parts.iter().all(|s| ident(s))
    });
    if !valid_path
        || !ident(symbol)
        || fields.len() > 4
        || !ident(&output.0)
        || fields.iter().any(|f| !ident(&f.0))
        || fields.iter().map(|f| &f.0).collect::<BTreeSet<_>>().len() != fields.len()
    {
        return Err("invalid scalar library interface".into());
    }
    let spec = json!({"entry":entry,"symbol":symbol,"fields":fields.iter().map(|(n,k)|json!([n,kind(*k)])).collect::<Vec<_>>(),"output":[output.0,kind(output.1)]});
    // All interpolated data is serialized JSON containing only validated ASCII identifiers.
    let s = serde_json::to_string(&spec.to_string()).map_err(|e| e.to_string())?;
    let code = match language {
        SourceLanguage::Python => format!(
            r#"import json,sys,importlib,importlib.util,pathlib
spec=json.loads({s})
def unique(pairs):
    d={{}}
    for k,v in pairs:
        if k in d: raise ValueError("duplicate key")
        d[k]=v
    return d
def valid(v,k):
    return (k=="integer" and type(v) is int and abs(v)<=9007199254740991) or (k=="boolean" and type(v) is bool) or (k=="text" and type(v) is str)
raw=sys.stdin.buffer.read(1048577)
if len(raw)>1048576: raise ValueError("request too large")
req=json.loads(raw,object_pairs_hook=unique)
if type(req) is not dict or set(req)!=set(n for n,k in spec["fields"]): raise ValueError("wrong fields")
if not all(valid(req[n],k) for n,k in spec["fields"]): raise ValueError("wrong types")
p=pathlib.Path(__file__).resolve().parent/spec["entry"]
if "/" in spec["entry"]:
    module=importlib.import_module(spec["entry"][:-3].replace("/","."))
    if pathlib.Path(module.__file__).resolve()!=p.resolve(): raise ValueError("unexpected module origin")
else:
    m=importlib.util.spec_from_file_location("composer_upstream",p)
    module=importlib.util.module_from_spec(m)
    sys.modules[m.name]=module
    m.loader.exec_module(module)
fn=getattr(module,spec["symbol"])
result=fn(*(req[n] for n,k in spec["fields"]))
name,k=spec["output"]
if not valid(result,k): raise ValueError("wrong result type")
out=json.dumps({{name:result}},allow_nan=False,separators=(",",":"))
if len(out.encode())>1048576: raise ValueError("output too large")
print(out)
"#
        ),
        SourceLanguage::JavaScript => format!(
            r#"const fs=require("node:fs"),path=require("node:path"),url=require("node:url");
const spec=JSON.parse({s});
function valid(v,k){{return k==="integer"?Number.isSafeInteger(v):k==="boolean"?typeof v==="boolean":k==="text"&&typeof v==="string";}}
(async()=>{{
 const raw=fs.readFileSync(0); if(raw.length>1048576) throw Error("request too large");
 const req=JSON.parse(raw);
 if(!req||Array.isArray(req)||typeof req!=="object"||Object.keys(req).length!==spec.fields.length||!spec.fields.every(([n,k])=>Object.hasOwn(req,n)&&valid(req[n],k))) throw Error("wrong request");
 const module=await import(url.pathToFileURL(path.join(__dirname,spec.entry)).href);
 const fn=spec.symbol==="default"?module.default:(Object.hasOwn(module,spec.symbol)?module[spec.symbol]:(module.default&&Object.hasOwn(module.default,spec.symbol)?module.default[spec.symbol]:undefined));
 if(typeof fn!=="function") throw Error("unsupported export");
 const result=await fn(...spec.fields.map(([n])=>req[n]));
 const [name,k]=spec.output;
 if(!valid(result,k)) throw Error("wrong result type");
 const out=JSON.stringify({{[name]:result}});
 if(Buffer.byteLength(out)>1048576) throw Error("output too large");
 process.stdout.write(out);
}})().catch(()=>{{process.exitCode=1;}});
"#
        ),
        _ => unreachable!(),
    };
    Ok(code)
}

pub(crate) struct LibraryProcessRequest<'a> {
    pub original: &'a Path,
    pub derived: &'a Path,
    pub entry: &'a Path,
    pub language: SourceLanguage,
    pub symbols: &'a [String],
    pub interface: &'a ReviewedProcessInterface,
    pub runtime_image_id: &'a str,
    pub cases: &'a [PolyglotContractCase],
}

pub(crate) fn prepare_library_process(
    provider: &dyn CompositionModel,
    request: LibraryProcessRequest<'_>,
) -> Result<PolyglotComponent, String> {
    let LibraryProcessRequest {
        original,
        derived,
        entry,
        language,
        symbols,
        interface,
        runtime_image_id,
        cases,
    } = request;
    if interface.input.len() > 4 || interface.output.len() != 1 || cases.is_empty() {
        return Err("library adapter requires bounded independent scalar contract".into());
    }
    let entry_text = entry
        .to_str()
        .ok_or("invalid library path")?
        .replace('\\', "/");
    let entry = entry_text.as_str();
    let fields = interface
        .input
        .iter()
        .map(|f| (f.name.clone(), f.kind))
        .collect::<Vec<_>>();
    let output = (interface.output[0].name.clone(), interface.output[0].kind);
    let mut names = symbols
        .iter()
        .filter(|n| ident(n))
        .cloned()
        .collect::<BTreeSet<_>>();
    if language == SourceLanguage::JavaScript
        && symbols
            .iter()
            .any(|s| s == "module.exports" || s == "default")
    {
        names.insert("default".into());
    }
    if names.is_empty() || names.len() > 16 {
        return Err("no bounded callable inventory".into());
    }
    fn permutations(v: &mut Vec<usize>, n: usize, out: &mut Vec<Vec<usize>>) {
        if v.len() == n {
            out.push(v.clone());
            return;
        }
        for i in 0..n {
            if !v.contains(&i) {
                v.push(i);
                permutations(v, n, out);
                v.pop();
            }
        }
    }
    let mut orders = vec![];
    permutations(&mut vec![], fields.len(), &mut orders);
    let candidates = names
        .iter()
        .flat_map(|n| orders.iter().map(move |o| (n, o)))
        .collect::<Vec<_>>();
    if candidates.len() > 64 {
        return Err("library call candidate budget exceeded".into());
    }
    let choices=candidates.iter().enumerate().map(|(i,(n,o))|json!({"candidate_id":format!("call-{i}"),"symbol":n,"argument_order":o.iter().map(|&i|&fields[i].0).collect::<Vec<_>>()})).collect::<Vec<_>>();
    let i=crate::assisted::retry_json::<Choice,_>(provider,crate::unified_construction::SELECT_STAGE,
        json!({"purpose":interface.description,"input_fields":interface.input,"output_fields":interface.output,"candidates":choices}),
        |c| match c.candidate_id{None=>Ok(None),Some(id)=>candidates.iter().enumerate().find(|(i,_)|id==format!("call-{i}")).map(|(i,_)|Some(i)).ok_or("invalid library call candidate".into())})?.ok_or("model declined library interface")?;
    let (symbol, order) = candidates[i];
    let ordered = order.iter().map(|&i| fields[i].clone()).collect::<Vec<_>>();
    let code = render(language, entry, symbol, &ordered, &output)?;
    let name = if language == SourceLanguage::Python {
        "composer_library_process.py"
    } else {
        "composer_library_process.cjs"
    };
    let verified = verify_capsule(original).map_err(|e| e.to_string())?;
    let mut manifest = verified.manifest.clone();
    if !manifest.included_source_files.contains(&entry.into())
        || manifest.files.iter().any(|f| {
            f.source_path
                .as_ref()
                .is_some_and(|p| p.to_string_lossy().eq_ignore_ascii_case(name))
                || f.capsule_path
                    .eq_ignore_ascii_case(&format!("source/{name}"))
        })
    {
        return Err("unverified entry or generated adapter collision".into());
    }
    fs::create_dir(derived).map_err(|e| e.to_string())?;
    for file in &manifest.files {
        let dest = derived.join(&file.capsule_path);
        fs::create_dir_all(dest.parent().ok_or("invalid artifact path")?)
            .map_err(|e| e.to_string())?;
        fs::copy(verified.root.join(&file.capsule_path), dest).map_err(|e| e.to_string())?;
    }
    let rel = format!("source/{name}");
    fs::write(derived.join(&rel), &code).map_err(|e| e.to_string())?;
    let digest = hash(code.as_bytes());
    manifest.files.push(CapsuleFile {
        source_path: Some(name.into()),
        capsule_path: rel,
        file_kind: "source".into(),
        size_bytes: code.len() as u64,
        sha256: digest.clone(),
    });
    manifest.included_source_files.push(name.into());
    manifest.capsule_id = format!(
        "library-{}",
        hash(format!("{}{}", verified.verification.manifest_sha256, digest).as_bytes())
    );
    manifest.boundary_warnings.push(format!(
        "Generated scalar bridge is derived, not upstream commit content; parent manifest {}",
        verified.verification.manifest_sha256
    ));
    fs::write(
        derived.join("manifest.json"),
        serde_json::to_vec_pretty(&manifest).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    verify_capsule(derived).map_err(|e| e.to_string())?;
    Ok(PolyglotComponent {
        capsule_root: derived.into(),
        language,
        entrypoint: name.into(),
        runtime_image_id: runtime_image_id.into(),
        contract_cases: cases.to_vec(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    // Diagnostic uses two separately source-reviewed, blob-verified upstream
    // files prepared by tests/test_live_library_bridge.py. No package install.
    #[test]
    #[ignore = "requires reviewed pinned upstream fixture and local Docker images"]
    fn live_reviewed_library_bridge() {
        use std::{
            io::Write,
            process::{Command, Stdio},
        };
        let root = std::path::PathBuf::from(std::env::var("COMPOSER_LIBRARY_FIXTURE").unwrap());
        let fixtures = [
            (
                SourceLanguage::Python,
                "python",
                "upstream.py",
                "greatest_common_divisor",
                vec![
                    ("a".into(), ApiScalar::Integer),
                    ("b".into(), ApiScalar::Integer),
                ],
                ("gcd".into(), ApiScalar::Integer),
                "COMPOSER_PYTHON_IMAGE_ID",
                "python3",
                vec![
                    (json!({"a":24,"b":40}), json!({"gcd":8})),
                    (json!({"a":-9,"b":6}), json!({"gcd":3})),
                    (json!({"a":17,"b":11}), json!({"gcd":1})),
                ],
                json!({"a":true,"b":3}),
            ),
            (
                SourceLanguage::JavaScript,
                "javascript",
                "index.js",
                "default",
                vec![("text".into(), ApiScalar::Text)],
                ("numeric".into(), ApiScalar::Boolean),
                "COMPOSER_NODE_IMAGE_ID",
                "node",
                vec![
                    (json!({"text":"42"}), json!({"numeric":true})),
                    (json!({"text":"not a number"}), json!({"numeric":false})),
                    (json!({"text":" "}), json!({"numeric":false})),
                ],
                json!({"text":42}),
            ),
            (
                SourceLanguage::JavaScript,
                "wordcount",
                "index.js",
                "default",
                vec![("text".into(), ApiScalar::Text)],
                ("count".into(), ApiScalar::Integer),
                "COMPOSER_WORDCOUNT_IMAGE_ID",
                "node",
                vec![
                    (json!({"text":"one two three"}), json!({"count":3})),
                    (json!({"text":"<p>hello world</p>"}), json!({"count":2})),
                    (json!({"text":""}), json!({"count":0})),
                ],
                json!({"text":42}),
            ),
        ];
        for (lang, folder, entry, symbol, fields, output, image_var, exe, cases, bad) in fixtures {
            let dir = root.join(folder);
            let wrapper = if lang == SourceLanguage::Python {
                "bridge.py"
            } else {
                "bridge.cjs"
            };
            fs::write(
                dir.join(wrapper),
                render(lang, entry, symbol, &fields, &output).unwrap(),
            )
            .unwrap();
            let image = std::env::var(image_var).unwrap();
            assert!(
                image.len() == 71
                    && image.starts_with("sha256:")
                    && image[7..]
                        .bytes()
                        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            );
            let run = |input: serde_json::Value| {
                let mut child = Command::new("docker")
                    .args([
                        "run",
                        "--rm",
                        "-i",
                        "--pull=never",
                        "--network=none",
                        "--ipc=none",
                        "--read-only",
                        "--cap-drop=ALL",
                        "--security-opt=no-new-privileges",
                        "--pids-limit=32",
                        "--memory=256m",
                        "--cpus=1",
                        "--user",
                        "65534:65534",
                        "--mount",
                        &format!("type=bind,source={},target=/input,readonly", dir.display()),
                        "--entrypoint",
                        "timeout",
                        &image,
                        "15",
                        exe,
                        &format!("/input/{wrapper}"),
                    ])
                    .stdin(Stdio::piped())
                    .stdout(Stdio::piped())
                    .stderr(Stdio::piped())
                    .spawn()
                    .unwrap();
                child
                    .stdin
                    .take()
                    .unwrap()
                    .write_all(input.to_string().as_bytes())
                    .unwrap();
                child.wait_with_output().unwrap()
            };
            for (input, expected) in cases {
                let result = run(input);
                assert!(
                    result.status.success(),
                    "{}",
                    String::from_utf8_lossy(&result.stderr)
                );
                assert_eq!(
                    serde_json::from_slice::<serde_json::Value>(&result.stdout).unwrap(),
                    expected
                );
            }
            assert!(!run(bad).status.success());
            println!("{folder}: 3 independent positive cases and 1 invalid-type rejection passed");
        }
    }

    #[test]
    fn adapter_rejects_injection_and_uses_typed_scalar_guards() {
        let fields = vec![("text".into(), ApiScalar::Text)];
        let output = ("length".into(), ApiScalar::Integer);
        for (lang, entry) in [
            (SourceLanguage::Python, "main.py"),
            (SourceLanguage::JavaScript, "index.js"),
        ] {
            assert!(
                render(lang, entry, "length", &fields, &output)
                    .unwrap()
                    .contains("wrong result type")
            );
            assert!(render(lang, "../evil.py", "length", &fields, &output).is_err());
            assert!(render(lang, entry, "x;evil", &fields, &output).is_err());
        }
    }
}
