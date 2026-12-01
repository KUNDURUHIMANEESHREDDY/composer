//! Opt-in real package acceptance; no packages are downloaded by this test.
//! Operator-provisioned immutable images and reviewed caches are required.
use super::*;
use crate::{
    PolyglotComponent, PolyglotContractCase, PolyglotPipelineCase,
    compose_verified_polyglot_with_dependencies,
};
use composer_intelligence::{CapsuleOptions, analyze_repository, create_feature_capsule};
use serde_json::json;

struct Scratch(PathBuf);
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
#[ignore = "requires reviewed requests wheelhouse, zlib pkg-config metadata, trusted Python and GCC Docker image IDs"]
fn live_dependency_aware_polyglot_real_packages() {
    let scratch =
        Scratch(std::env::temp_dir().join(format!("composer-live-deps-{}", uuid::Uuid::new_v4())));
    let root = &scratch.0;
    fs::create_dir_all(root).unwrap();
    let target = root.join("target");
    fs::create_dir(&target).unwrap();
    fs::write(target.join("README.md"), "untouched").unwrap();
    let fixture = |id: &str,
                   language,
                   entry: &str,
                   contents: &str,
                   seed: &str,
                   image: &str,
                   input,
                   expected_output| {
        let src = root.join(format!("{id}-src"));
        fs::create_dir_all(&src).unwrap();
        fs::write(src.join("LICENSE-MIT"), "MIT License\n").unwrap();
        fs::write(src.join(entry), contents).unwrap();
        let graph = analyze_repository(&src).unwrap();
        let symbol = graph
            .symbols
            .iter()
            .find(|s| s.name == seed)
            .unwrap()
            .id
            .clone();
        let capsule = root.join(id);
        create_feature_capsule(
            &graph,
            &CapsuleOptions {
                capability_id: id.into(),
                description: "dependency integration fixture".into(),
                seed_symbol_ids: vec![symbol],
                output_dir: capsule.clone(),
            },
        )
        .unwrap();
        PolyglotComponent {
            capsule_root: capsule,
            language,
            entrypoint: entry.into(),
            runtime_image_id: std::env::var(image).unwrap(),
            contract_cases: vec![PolyglotContractCase {
                input,
                expected_output,
            }],
        }
    };
    let py = fixture(
        "python-requests",
        SourceLanguage::Python,
        "main.py",
        "import json,sys,requests,idna\ndef encode(v):\n    assert requests.__version__\n    return idna.encode(v).decode('ascii')\nprint(json.dumps({'value':encode(json.load(sys.stdin)['value'])}))\n",
        "encode",
        "COMPOSER_PYTHON_IMAGE_ID",
        json!({"value":"bücher"}),
        json!({"value":"xn--bcher-kva"}),
    );
    let c = fixture(
        "c-zlib",
        SourceLanguage::C,
        "main.c",
        r#"#include <stdio.h>
#include <string.h>
#include <zlib.h>
int main(void) {
  char s[128]; if (scanf("{\"value\":\"%127[^\"]\"}", s)!=1) return 1;
  printf("{\"value\":%lu}", (unsigned long)crc32(0, (const Bytef*)s, (uInt)strlen(s)));
  return 0;
}
"#,
        "main",
        "COMPOSER_GCC_IMAGE_ID",
        json!({"value":"123456789"}),
        json!({"value":3421780262u64}),
    );
    let version = std::env::var("COMPOSER_ZLIB_VERSION").unwrap();
    let requests = vec![
        PolyglotDependencyRequest {
            component_index: 0,
            ecosystem: "python".into(),
            requirements: BTreeMap::from([("requests".into(), "==2.32.5".into())]),
            cache: PathBuf::from(std::env::var_os("COMPOSER_REQUESTS_WHEELHOUSE").unwrap()),
            reviewed_local_cache: true,
        },
        PolyglotDependencyRequest {
            component_index: 1,
            ecosystem: "cpp".into(),
            requirements: BTreeMap::from([("zlib".into(), format!("= {version}"))]),
            cache: PathBuf::from(std::env::var_os("COMPOSER_ZLIB_PC_CACHE").unwrap()),
            reviewed_local_cache: true,
        },
    ];
    let options = PolyglotOptions {
        components: vec![py, c],
        pipeline_cases: vec![PolyglotPipelineCase {
            input: json!({"value":"123456789"}),
            expected_output: json!({"value":3421780262u64}),
        }],
        target_root: target.clone(),
        output_root: root.join("published"),
        license_reviewed: true,
    };
    let result = compose_verified_polyglot_with_dependencies(&options, &requests).unwrap();
    let report: serde_json::Value =
        serde_json::from_slice(&fs::read(result.evidence_path).unwrap()).unwrap();
    let closures = report["reviewed_dependency_closures"].as_array().unwrap();
    assert_eq!(closures.len(), 2);
    assert!(
        closures[0]["resolution"]["packages"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["name"] == "idna")
    );
    assert!(
        closures[1]["resolution"]["packages"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["name"] == "zlib")
    );
    assert_eq!(result.pipeline_cases_passed, 1);
    let mut bad = options.clone();
    bad.output_root = root.join("rejected");
    bad.pipeline_cases[0].expected_output = json!({"value":0});
    assert!(compose_verified_polyglot_with_dependencies(&bad, &requests).is_err());
    assert!(!bad.output_root.exists());
    assert_eq!(
        fs::read_to_string(target.join("README.md")).unwrap(),
        "untouched"
    );
}

#[test]
#[ignore = "requires reviewed real npm is-odd/is-number archives and Go uuid proxy plus exact Node/Go runtime images"]
fn live_npm_go_dependency_aware_pipeline() {
    let scratch = Scratch(
        std::env::temp_dir().join(format!("composer-live-npm-go-{}", uuid::Uuid::new_v4())),
    );
    let root = &scratch.0;
    fs::create_dir_all(root).unwrap();
    let target = root.join("target");
    fs::create_dir(&target).unwrap();
    fs::write(target.join("README.md"), "untouched").unwrap();
    let fixture = |id: &str,
                   language,
                   entry: &str,
                   contents: &str,
                   seed: &str,
                   image: &str,
                   input,
                   expected_output| {
        let src = root.join(format!("{id}-src"));
        fs::create_dir_all(&src).unwrap();
        fs::write(src.join("LICENSE-MIT"), "MIT License\n").unwrap();
        fs::write(src.join(entry), contents).unwrap();
        let graph = analyze_repository(&src).unwrap();
        let symbol = graph
            .symbols
            .iter()
            .find(|s| s.name == seed)
            .unwrap()
            .id
            .clone();
        let capsule = root.join(id);
        create_feature_capsule(
            &graph,
            &CapsuleOptions {
                capability_id: id.into(),
                description: "real npm/Go dependency integration".into(),
                seed_symbol_ids: vec![symbol],
                output_dir: capsule.clone(),
            },
        )
        .unwrap();
        PolyglotComponent {
            capsule_root: capsule,
            language,
            entrypoint: entry.into(),
            runtime_image_id: std::env::var(image).unwrap(),
            contract_cases: vec![PolyglotContractCase {
                input,
                expected_output,
            }],
        }
    };
    let node = fixture(
        "npm-is-odd",
        SourceLanguage::JavaScript,
        "main.js",
        "const fs=require('node:fs'); const odd=require('is-odd'); function classify(n){ return odd(n); } const v=JSON.parse(fs.readFileSync(0,'utf8')); console.log(JSON.stringify({value:classify(v.value)}));\n",
        "classify",
        "COMPOSER_NODE_IMAGE_ID",
        json!({"value":5}),
        json!({"value":true}),
    );
    let go = fixture(
        "go-uuid",
        SourceLanguage::Go,
        "main.go",
        r#"package main
import ("encoding/json"; "os"; "github.com/google/uuid")
func main() {
 var input struct { Value bool }; if err:=json.NewDecoder(os.Stdin).Decode(&input); err!=nil { panic(err) }
 value := uuid.Nil
 if input.Value { value=uuid.MustParse("550e8400-e29b-41d4-a716-446655440000") }
 if err:=json.NewEncoder(os.Stdout).Encode(map[string]string{"value":value.String()}); err!=nil { panic(err) }
}
"#,
        "main",
        "COMPOSER_GO_IMAGE_ID",
        json!({"value":true}),
        json!({"value":"550e8400-e29b-41d4-a716-446655440000"}),
    );
    let requests = vec![
        PolyglotDependencyRequest {
            component_index: 0,
            ecosystem: "npm".into(),
            requirements: BTreeMap::from([("is-odd".into(), "3.0.1".into())]),
            cache: PathBuf::from(std::env::var_os("COMPOSER_IS_ODD_NPM_CACHE").unwrap()),
            reviewed_local_cache: true,
        },
        PolyglotDependencyRequest {
            component_index: 1,
            ecosystem: "go".into(),
            requirements: BTreeMap::from([("github.com/google/uuid".into(), "v1.6.0".into())]),
            cache: PathBuf::from(std::env::var_os("COMPOSER_UUID_GO_PROXY").unwrap()),
            reviewed_local_cache: true,
        },
    ];
    let options = PolyglotOptions {
        components: vec![node, go],
        pipeline_cases: vec![
            PolyglotPipelineCase {
                input: json!({"value":5}),
                expected_output: json!({"value":"550e8400-e29b-41d4-a716-446655440000"}),
            },
            PolyglotPipelineCase {
                input: json!({"value":4}),
                expected_output: json!({"value":"00000000-0000-0000-0000-000000000000"}),
            },
        ],
        target_root: target.clone(),
        output_root: root.join("published"),
        license_reviewed: true,
    };
    let result = compose_verified_polyglot_with_dependencies(&options, &requests).unwrap();
    assert_eq!(result.pipeline_cases_passed, 2);
    let report: serde_json::Value =
        serde_json::from_slice(&fs::read(result.evidence_path).unwrap()).unwrap();
    let closures = report["reviewed_dependency_closures"].as_array().unwrap();
    assert!(
        closures[0]["resolution"]["packages"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["path"] == "node_modules/is-number")
    );
    assert!(
        closures[1]["resolution"]["packages"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["name"] == "github.com/google/uuid")
    );
    let mut bad = options.clone();
    bad.output_root = root.join("rejected");
    bad.pipeline_cases[1].expected_output = json!({"value":"wrong"});
    assert!(compose_verified_polyglot_with_dependencies(&bad, &requests).is_err());
    assert!(!bad.output_root.exists());
    assert_eq!(
        fs::read_to_string(target.join("README.md")).unwrap(),
        "untouched"
    );
}

#[test]
#[ignore = "requires approved local Cargo registry and exact Rust runtime image"]
fn live_cargo_dependency_contract() {
    let scratch =
        Scratch(std::env::temp_dir().join(format!("composer-live-cargo-{}", uuid::Uuid::new_v4())));
    let root = &scratch.0;
    let source = root.join("source");
    let target = root.join("target");
    fs::create_dir_all(source.join("src")).unwrap();
    fs::create_dir_all(&target).unwrap();
    fs::write(target.join("README.md"), "untouched").unwrap();
    fs::write(source.join("LICENSE-MIT"), "MIT License\n").unwrap();
    fs::write(source.join("Cargo.toml"), "[package]\nname = \"composer-cargo-fixture\"\nversion = \"0.1.0\"\nedition = \"2021\"\n[dependencies]\nitoa = \"=1.0.18\"\n").unwrap();
    fs::write(
        source.join("src/main.rs"),
        r#"use std::io::{self, Read};
fn main() {
    let mut input = String::new();
    io::stdin().read_to_string(&mut input).unwrap();
    let value: i64 = input.trim().parse().unwrap();
    let mut buffer = itoa::Buffer::new();
    println!("{}", buffer.format(value * 2));
}
"#,
    )
    .unwrap();
    let graph = analyze_repository(&source).unwrap();
    let seed = graph
        .symbols
        .iter()
        .find(|s| s.name == "main")
        .unwrap()
        .id
        .clone();
    let capsule = root.join("capsule");
    create_feature_capsule(
        &graph,
        &CapsuleOptions {
            capability_id: "cargo-fixture".into(),
            description: "real cached itoa contract".into(),
            seed_symbol_ids: vec![seed],
            output_dir: capsule.clone(),
        },
    )
    .unwrap();
    let component = PolyglotComponent {
        capsule_root: capsule,
        language: SourceLanguage::Rust,
        entrypoint: "Cargo.toml".into(),
        runtime_image_id: std::env::var("COMPOSER_RUST_IMAGE_ID").unwrap(),
        contract_cases: vec![PolyglotContractCase {
            input: json!(21),
            expected_output: json!(42),
        }],
    };
    let py_source = root.join("python");
    fs::create_dir(&py_source).unwrap();
    fs::write(py_source.join("LICENSE-MIT"), "MIT License\n").unwrap();
    fs::write(py_source.join("main.py"), "import json,sys\ndef transform(x):\n    return x+1\nprint(json.dumps(transform(json.load(sys.stdin))))\n").unwrap();
    let graph = analyze_repository(&py_source).unwrap();
    let seed = graph
        .symbols
        .iter()
        .find(|s| s.name == "transform")
        .unwrap()
        .id
        .clone();
    let capsule = root.join("py-capsule");
    create_feature_capsule(
        &graph,
        &CapsuleOptions {
            capability_id: "python-step".into(),
            description: "independent python step".into(),
            seed_symbol_ids: vec![seed],
            output_dir: capsule.clone(),
        },
    )
    .unwrap();
    let py = PolyglotComponent {
        capsule_root: capsule,
        language: SourceLanguage::Python,
        entrypoint: "main.py".into(),
        runtime_image_id: std::env::var("COMPOSER_PYTHON_IMAGE_ID").unwrap(),
        contract_cases: vec![PolyglotContractCase {
            input: json!(10),
            expected_output: json!(11),
        }],
    };
    let options = PolyglotOptions {
        components: vec![component, py],
        pipeline_cases: vec![PolyglotPipelineCase {
            input: json!(-7),
            expected_output: json!(-13),
        }],
        target_root: target.clone(),
        output_root: root.join("published"),
        license_reviewed: true,
    };
    let req = PolyglotDependencyRequest {
        component_index: 0,
        ecosystem: "cargo".into(),
        requirements: BTreeMap::from([("itoa".into(), "=1.0.18".into())]),
        cache: PathBuf::from(std::env::var_os("COMPOSER_CARGO_LOCAL_REGISTRY").unwrap()),
        reviewed_local_cache: true,
    };
    let result = compose_verified_polyglot_with_dependencies(&options, &[req.clone()]).unwrap();
    let report: serde_json::Value =
        serde_json::from_slice(&fs::read(result.evidence_path).unwrap()).unwrap();
    assert_eq!(
        report["dependency_graph"]["nodes"]
            .as_array()
            .unwrap()
            .len(),
        3
    );
    assert_eq!(result.pipeline_cases_passed, 1);
    let mut bad = options.clone();
    bad.output_root = root.join("rejected");
    bad.pipeline_cases[0].expected_output = json!(0);
    assert!(compose_verified_polyglot_with_dependencies(&bad, &[req]).is_err());
    assert!(!bad.output_root.exists());
    assert_eq!(
        fs::read_to_string(target.join("README.md")).unwrap(),
        "untouched"
    );
}
