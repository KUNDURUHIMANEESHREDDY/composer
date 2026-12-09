//! Insert a reviewed C++ ABI component into the existing polyglot verifier.
use crate::{DecisionBinding, EngineEvidence, executor::execute_binding};
use composer_integration::{
    NativeAbiDraft, OwnedNativeAbiSpec, PolyglotComponent, PolyglotContractCase, PolyglotOptions,
    StructuredNativeAbiSpec, compile_owned_native_abi, compile_structured_native_abi,
    verify_capsule,
};
use composer_intelligence::{CapsuleFile, SourceLanguage};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NativeAbiStage {
    pub after_component: usize,
    pub capsule_root: PathBuf,
    pub signature: OwnedNativeAbiSpec,
    pub translation_units: Vec<String>,
    /// Immutable image containing both g++ and Python 3.
    pub runtime_image_id: String,
    pub contract_cases: Vec<PolyglotContractCase>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StructuredNativeAbiStage {
    pub after_component: usize,
    pub capsule_root: PathBuf,
    pub signature: StructuredNativeAbiSpec,
    pub translation_units: Vec<String>,
    pub runtime_image_id: String,
    pub contract_cases: Vec<PolyglotContractCase>,
}
struct StageConfig<'a> {
    after_component: usize,
    capsule_root: &'a Path,
    header: &'a str,
    translation_units: &'a [String],
    runtime_image_id: &'a str,
    contract_cases: &'a [PolyglotContractCase],
    argument_names: Option<&'a [String]>,
}

struct Scratch(PathBuf);
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn hash(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
fn flat_unit(s: &str) -> bool {
    s.strip_suffix(".cpp").is_some_and(|n| {
        !n.is_empty()
            && n.len() <= 48
            && n.as_bytes()[0].is_ascii_alphabetic()
            && n.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
    }) && !s.to_ascii_lowercase().starts_with("composer_")
}
fn valid_image(s: &str) -> bool {
    s.len() == 71
        && s.starts_with("sha256:")
        && s[7..]
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
fn validate_stage(options: &PolyglotOptions, stage: &StageConfig<'_>) -> Result<(), String> {
    if !options.license_reviewed
        || !(2..=4).contains(&options.components.len())
        || stage.after_component >= options.components.len() - 1
        || options.pipeline_cases.is_empty()
        || options.output_root.exists()
        || !(1..=32).contains(&stage.contract_cases.len())
        || !valid_image(stage.runtime_image_id)
        || !(1..=8).contains(&stage.translation_units.len())
        || stage.translation_units.iter().any(|u| !flat_unit(u))
        || stage
            .translation_units
            .iter()
            .map(|u| u.to_ascii_lowercase())
            .collect::<BTreeSet<_>>()
            .len()
            != stage.translation_units.len()
    {
        return Err("invalid reviewed ABI stage".into());
    }
    Ok(())
}

fn derived_capsule(
    stage: &StageConfig<'_>,
    draft: NativeAbiDraft,
    dest: &Path,
) -> Result<(), String> {
    let names = serde_json::to_string(&stage.argument_names).map_err(|e| e.to_string())?;
    let names = if stage.argument_names.is_some() {
        names
    } else {
        "None".into()
    };
    let original = verify_capsule(stage.capsule_root).map_err(|e| e.to_string())?;
    let mut manifest = original.manifest.clone();
    // Every selected compilation unit and header must be in the reviewed capsule.
    for name in stage
        .translation_units
        .iter()
        .map(String::as_str)
        .chain(std::iter::once(stage.header))
    {
        if !manifest
            .files
            .iter()
            .any(|f| f.file_kind == "source" && f.source_path.as_deref() == Some(Path::new(name)))
        {
            return Err(format!("native source not verified: {name}"));
        }
    }
    let generated = ["composer_abi.h", "composer_abi.cpp", "composer_abi_main.py"];
    for name in generated {
        if manifest.files.iter().any(|f| {
            f.source_path
                .as_ref()
                .is_some_and(|p| p.to_string_lossy().eq_ignore_ascii_case(name))
                || f.capsule_path
                    .replace('\\', "/")
                    .eq_ignore_ascii_case(&format!("source/{name}"))
        }) {
            return Err("generated native adapter path collision".into());
        }
    }
    // Copy only manifest-listed artifacts. Verification of the new tree checks
    // the copied hashes again before any execution or publication.
    fs::create_dir(dest).map_err(|e| e.to_string())?;
    for file in &manifest.files {
        let path = dest.join(&file.capsule_path);
        fs::create_dir_all(path.parent().ok_or("invalid artifact path")?)
            .map_err(|e| e.to_string())?;
        fs::copy(original.root.join(&file.capsule_path), path).map_err(|e| e.to_string())?;
    }
    let units = serde_json::to_string(&stage.translation_units).map_err(|e| e.to_string())?;
    let process = format!(
        r#"
import json
import sys
import subprocess
import pathlib
import tempfile

def unique(pairs):
    value = {{}}
    for key, item in pairs:
        if key in value:
            raise ValueError("duplicate JSON key")
        value[key]=item
    return value

def main():
    raw=sys.stdin.buffer.read(1048577)
    if len(raw)>1048576:
        raise ValueError("input too large")
    request=json.loads(raw,object_pairs_hook=unique)
    names={names}
    if names is None:
        if type(request) is not dict or set(request)!={{"args"}} or type(request["args"]) is not list:
            raise ValueError("expected args object")
        args=request["args"]
    else:
        if type(request) is not dict or set(request)!=set(names):
            raise ValueError("expected named argument object")
        args=[request[name] for name in names]
    root=pathlib.Path(__file__).resolve().parent
    with tempfile.TemporaryDirectory() as tmp:
        lib=str(pathlib.Path(tmp)/"libcomposer.so")
        units={units}
        subprocess.run(["g++","-std=c++17","-shared","-fPIC",str(root/"composer_abi.cpp"),*[str(root/u) for u in units],"-o",lib],check=True,timeout=30,stdout=sys.stderr)
        result=invoke(c.CDLL(lib),*args)
        print(json.dumps({{"result":result}},allow_nan=False,separators=(",",":")))

if __name__=="__main__":
    main()
"#
    );
    let mut identity = original.verification.manifest_sha256.clone();
    for (name, body) in [
        (generated[0], draft.header),
        (generated[1], draft.cpp),
        (generated[2], draft.python + &process),
    ] {
        let bytes = body.as_bytes();
        let path = format!("source/{name}");
        fs::create_dir_all(dest.join("source")).map_err(|e| e.to_string())?;
        fs::write(dest.join(&path), bytes).map_err(|e| e.to_string())?;
        let digest = hash(bytes);
        identity.push_str(&digest);
        manifest.files.push(CapsuleFile {
            source_path: Some(name.into()),
            capsule_path: path,
            file_kind: "source".into(),
            size_bytes: bytes.len() as u64,
            sha256: digest,
        });
        manifest.included_source_files.push(name.into());
    }
    manifest.capsule_id = format!("native-abi-{}", hash(identity.as_bytes()));
    manifest.boundary_warnings.push(format!("Generated ABI sources are derived artifacts, not upstream commit content; parent capsule manifest SHA256 {}",original.verification.manifest_sha256));
    fs::write(
        dest.join("manifest.json"),
        serde_json::to_vec_pretty(&manifest).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    verify_capsule(dest).map_err(|e| e.to_string())?;
    Ok(())
}

/// Insert generated native code as a Python process stage. The existing
/// isolated verifier owns all execution and atomic publication decisions.
pub fn compose_native_abi_polyglot(
    options: &PolyglotOptions,
    stage: &NativeAbiStage,
) -> Result<EngineEvidence, String> {
    let config = StageConfig {
        after_component: stage.after_component,
        capsule_root: &stage.capsule_root,
        header: &stage.signature.header,
        translation_units: &stage.translation_units,
        runtime_image_id: &stage.runtime_image_id,
        contract_cases: &stage.contract_cases,
        argument_names: None,
    };
    compose_native_draft(
        options,
        &config,
        compile_owned_native_abi(&stage.signature)?,
    )
}
pub fn compose_structured_native_abi_polyglot(
    options: &PolyglotOptions,
    stage: &StructuredNativeAbiStage,
) -> Result<EngineEvidence, String> {
    let config = StageConfig {
        after_component: stage.after_component,
        capsule_root: &stage.capsule_root,
        header: &stage.signature.header,
        translation_units: &stage.translation_units,
        runtime_image_id: &stage.runtime_image_id,
        contract_cases: &stage.contract_cases,
        argument_names: None,
    };
    compose_native_draft(
        options,
        &config,
        compile_structured_native_abi(&stage.signature)?,
    )
}
/// Materialize a reviewed native function as a named-input process for the shared graph verifier.
pub(crate) fn prepare_named_native_component(
    stage: &StructuredNativeAbiStage,
    names: &[String],
    capsule: &Path,
) -> Result<PolyglotComponent, String> {
    let ident = |s: &str| {
        !s.is_empty()
            && s.len() <= 48
            && s.as_bytes()[0].is_ascii_alphabetic()
            && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
            && !matches!(s, "constructor" | "prototype")
    };
    if names.len() != stage.signature.parameters.len()
        || names.iter().any(|s| !ident(s))
        || names.iter().collect::<BTreeSet<_>>().len() != names.len()
        || !valid_image(&stage.runtime_image_id)
        || !(1..=8).contains(&stage.translation_units.len())
        || stage.translation_units.iter().any(|u| !flat_unit(u))
        || stage
            .translation_units
            .iter()
            .map(|u| u.to_ascii_lowercase())
            .collect::<BTreeSet<_>>()
            .len()
            != stage.translation_units.len()
        || !(1..=32).contains(&stage.contract_cases.len())
    {
        return Err("invalid reviewed named ABI stage".into());
    }
    let config = StageConfig {
        after_component: 0,
        capsule_root: &stage.capsule_root,
        header: &stage.signature.header,
        translation_units: &stage.translation_units,
        runtime_image_id: &stage.runtime_image_id,
        contract_cases: &stage.contract_cases,
        argument_names: Some(names),
    };
    derived_capsule(
        &config,
        compile_structured_native_abi(&stage.signature)?,
        capsule,
    )?;
    Ok(PolyglotComponent {
        capsule_root: capsule.to_owned(),
        language: SourceLanguage::Python,
        entrypoint: "composer_abi_main.py".into(),
        runtime_image_id: stage.runtime_image_id.clone(),
        contract_cases: stage.contract_cases.clone(),
    })
}
fn compose_native_draft(
    options: &PolyglotOptions,
    stage: &StageConfig<'_>,
    draft: NativeAbiDraft,
) -> Result<EngineEvidence, String> {
    validate_stage(options, stage)?;
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|e| e.to_string())?
        .as_nanos();
    let path = std::env::temp_dir().join(format!(
        "composer-native-abi-{}-{nonce}",
        std::process::id()
    ));
    fs::create_dir(&path).map_err(|e| e.to_string())?;
    let scratch = Scratch(path);
    let capsule = scratch.0.join("derived");
    derived_capsule(stage, draft, &capsule)?;
    let mut next = options.clone();
    next.components.insert(
        stage.after_component + 1,
        PolyglotComponent {
            capsule_root: capsule,
            language: SourceLanguage::Python,
            entrypoint: "composer_abi_main.py".into(),
            runtime_image_id: stage.runtime_image_id.to_owned(),
            contract_cases: stage.contract_cases.to_vec(),
        },
    );
    execute_binding(&DecisionBinding::VerifyPolyglot { options: next }, &[]).map_err(|e| e.message)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires local immutable GCC/Python and Node Docker images"]
    fn live_owned_native_abi_orchestrated_pipeline() {
        use composer_integration::{NativeValue, PolyglotPipelineCase};
        use composer_intelligence::{CapsuleOptions, analyze_repository, create_feature_capsule};
        use serde_json::json;

        let path = std::env::temp_dir().join(format!(
            "composer-native-orchestration-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&path).unwrap();
        let scratch = Scratch(path);
        let root = &scratch.0;
        let python = std::env::var("COMPOSER_PYTHON_IMAGE_ID").unwrap();
        let node = std::env::var("COMPOSER_NODE_IMAGE_ID").unwrap();
        let native = std::env::var("COMPOSER_GCC_IMAGE_ID").unwrap();
        let target = root.join("target");
        fs::create_dir(&target).unwrap();
        fs::write(target.join("README.md"), "original target\n").unwrap();
        let make_capsule = |id: &str, files: &[(&str, &str)], seed: &str| {
            let source = root.join(format!("{id}-source"));
            fs::create_dir(&source).unwrap();
            fs::write(source.join("LICENSE-MIT"), "MIT test fixture\n").unwrap();
            for (name, body) in files {
                fs::write(source.join(name), body).unwrap();
            }
            let graph = analyze_repository(&source).unwrap();
            let symbols = graph
                .symbols
                .iter()
                .filter(|s| s.name == seed)
                .map(|s| s.id.clone())
                .collect::<Vec<_>>();
            assert!(!symbols.is_empty(), "missing seed {seed}");
            let output = root.join(format!("{id}-capsule"));
            create_feature_capsule(
                &graph,
                &CapsuleOptions {
                    capability_id: id.into(),
                    description: format!("Locally authored {id} fixture"),
                    seed_symbol_ids: symbols,
                    output_dir: output.clone(),
                },
            )
            .unwrap();
            output
        };
        let before = make_capsule(
            "prepare",
            &[(
                "main.py",
                "import sys,json\ndef prepare(x): return {'args':[x,5]}\nif __name__=='__main__': print(json.dumps(prepare(json.load(sys.stdin)['x'])))\n",
            )],
            "prepare",
        );
        let after = make_capsule(
            "finish",
            &[(
                "main.js",
                "const fs=require('fs'); function finish(v){return {total:v+1};} const x=JSON.parse(fs.readFileSync(0,'utf8')); console.log(JSON.stringify(finish(x.result)));\n",
            )],
            "finish",
        );
        let cpp = make_capsule(
            "native-math",
            &[
                (
                    "math.hpp",
                    "#include <stdint.h>\nint64_t combine(int64_t a, int64_t b);\n",
                ),
                (
                    "math.cpp",
                    "#include \"math.hpp\"\nint64_t combine(int64_t a, int64_t b) {return a*2+b;}\n",
                ),
            ],
            "combine",
        );
        let case = |input, expected_output| PolyglotContractCase {
            input,
            expected_output,
        };
        let options = PolyglotOptions {
            components: vec![
                PolyglotComponent {
                    capsule_root: before,
                    language: SourceLanguage::Python,
                    entrypoint: "main.py".into(),
                    runtime_image_id: python,
                    contract_cases: vec![
                        case(json!({"x":4}), json!({"args":[4,5]})),
                        case(json!({"x":-4}), json!({"args":[-4,5]})),
                    ],
                },
                PolyglotComponent {
                    capsule_root: after,
                    language: SourceLanguage::JavaScript,
                    entrypoint: "main.js".into(),
                    runtime_image_id: node,
                    contract_cases: vec![
                        case(json!({"result":13}), json!({"total":14})),
                        case(json!({"result":-3}), json!({"total":-2})),
                    ],
                },
            ],
            pipeline_cases: vec![
                PolyglotPipelineCase {
                    input: json!({"x":4}),
                    expected_output: json!({"total":14}),
                },
                PolyglotPipelineCase {
                    input: json!({"x":-4}),
                    expected_output: json!({"total":-2}),
                },
            ],
            target_root: target.clone(),
            output_root: root.join("published"),
            license_reviewed: true,
        };
        let mut stage = NativeAbiStage {
            after_component: 0,
            capsule_root: cpp,
            signature: OwnedNativeAbiSpec {
                header: "math.hpp".into(),
                function: "combine".into(),
                parameters: vec![NativeValue::I64, NativeValue::I64],
                result: NativeValue::I64,
            },
            translation_units: vec!["math.cpp".into()],
            runtime_image_id: native,
            contract_cases: vec![
                case(json!({"args":[4,5]}), json!({"result":13})),
                case(json!({"args":[-4,5]}), json!({"result":-3})),
            ],
        };
        let evidence = compose_native_abi_polyglot(&options, &stage).unwrap();
        assert_eq!(evidence.payload["components"].as_array().unwrap().len(), 3);
        assert_eq!(evidence.payload["pipeline_cases_passed"], 2);
        assert!(
            evidence.payload["components"]
                .as_array()
                .unwrap()
                .iter()
                .all(|c| c["contract_cases_passed"] == 2)
        );
        assert!(options.output_root.is_dir());
        assert_eq!(
            fs::read_to_string(target.join("README.md")).unwrap(),
            "original target\n"
        );
        let mut bad = options.clone();
        bad.output_root = root.join("rejected");
        stage.signature.result = NativeValue::I32;
        let error = compose_native_abi_polyglot(&bad, &stage).unwrap_err();
        assert!(error.contains("ABI signature mismatch"), "{error}");
        println!("incompatible ABI rejected: {error}");
        assert!(!bad.output_root.exists());
        assert_eq!(
            fs::read_to_string(target.join("README.md")).unwrap(),
            "original target\n"
        );
        println!(
            "3 components, 6 component contracts, 2 pipeline contracts; wrong ABI rejected without publication"
        );
    }

    #[test]
    fn rejects_path_and_duplicate_units() {
        assert!(flat_unit("math.cpp"));
        for s in [
            "../math.cpp",
            "math;evil.cpp",
            "composer_abi.cpp",
            "foo.cc",
            "foo bar.cpp",
        ] {
            assert!(!flat_unit(s));
        }
        assert!(!valid_image("gcc:latest"));
    }
}
