//! Opt-in real package acceptance; no packages are downloaded by this test.
//! Operator-provisioned immutable images and reviewed caches are required.
use super::*;
use crate::{PolyglotComponent, PolyglotContractCase, PolyglotPipelineCase,
    compose_verified_polyglot_with_dependencies};
use composer_intelligence::{CapsuleOptions, analyze_repository, create_feature_capsule};
use serde_json::json;

struct Scratch(PathBuf);
impl Drop for Scratch {
    fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); }
}

#[test]
#[ignore = "requires reviewed requests wheelhouse, zlib pkg-config metadata, trusted Python and GCC Docker image IDs"]
fn live_dependency_aware_polyglot_real_packages() {
    let scratch = Scratch(std::env::temp_dir().join(format!("composer-live-deps-{}", uuid::Uuid::new_v4())));
    let root = &scratch.0;
    fs::create_dir_all(root).unwrap();
    let target = root.join("target");
    fs::create_dir(&target).unwrap();
    fs::write(target.join("README.md"), "untouched").unwrap();
    let fixture = |id: &str, language, entry: &str, contents: &str, seed: &str, image: &str, input, expected_output| {
        let src = root.join(format!("{id}-src"));
        fs::create_dir_all(&src).unwrap();
        fs::write(src.join("LICENSE-MIT"), "MIT License\n").unwrap();
        fs::write(src.join(entry), contents).unwrap();
        let graph = analyze_repository(&src).unwrap();
        let symbol = graph.symbols.iter().find(|s| s.name == seed).unwrap().id.clone();
        let capsule = root.join(id);
        create_feature_capsule(&graph, &CapsuleOptions {
            capability_id: id.into(), description: "dependency integration fixture".into(),
            seed_symbol_ids: vec![symbol], output_dir: capsule.clone(),
        }).unwrap();
        PolyglotComponent {
            capsule_root: capsule, language, entrypoint: entry.into(),
            runtime_image_id: std::env::var(image).unwrap(),
            contract_cases: vec![PolyglotContractCase { input, expected_output }],
        }
    };
    let py = fixture("python-requests", SourceLanguage::Python, "main.py",
        "import json,sys,requests,idna\ndef encode(v):\n    assert requests.__version__\n    return idna.encode(v).decode('ascii')\nprint(json.dumps({'value':encode(json.load(sys.stdin)['value'])}))\n",
        "encode", "COMPOSER_PYTHON_IMAGE_ID", json!({"value":"bücher"}), json!({"value":"xn--bcher-kva"}));
    let c = fixture("c-zlib", SourceLanguage::C, "main.c",
        r#"#include <stdio.h>
#include <string.h>
#include <zlib.h>
int main(void) {
  char s[128]; if (scanf("{\"value\":\"%127[^\"]\"}", s)!=1) return 1;
  printf("{\"value\":%lu}", (unsigned long)crc32(0, (const Bytef*)s, (uInt)strlen(s)));
  return 0;
}
"#, "main", "COMPOSER_GCC_IMAGE_ID", json!({"value":"123456789"}), json!({"value":3421780262u64}));
    let version = std::env::var("COMPOSER_ZLIB_VERSION").unwrap();
    let requests = vec![
        PolyglotDependencyRequest { component_index: 0, ecosystem: "python".into(),
            requirements: BTreeMap::from([("requests".into(), "==2.32.5".into())]),
            cache: PathBuf::from(std::env::var_os("COMPOSER_REQUESTS_WHEELHOUSE").unwrap()), reviewed_local_cache: true },
        PolyglotDependencyRequest { component_index: 1, ecosystem: "cpp".into(),
            requirements: BTreeMap::from([("zlib".into(), format!("= {version}"))]),
            cache: PathBuf::from(std::env::var_os("COMPOSER_ZLIB_PC_CACHE").unwrap()), reviewed_local_cache: true },
    ];
    let options = PolyglotOptions {
        components: vec![py,c],
        pipeline_cases: vec![PolyglotPipelineCase { input: json!({"value":"123456789"}), expected_output: json!({"value":3421780262u64}) }],
        target_root: target.clone(), output_root: root.join("published"), license_reviewed: true,
    };
    let result = compose_verified_polyglot_with_dependencies(&options, &requests).unwrap();
    let report: serde_json::Value = serde_json::from_slice(&fs::read(result.evidence_path).unwrap()).unwrap();
    let closures = report["reviewed_dependency_closures"].as_array().unwrap();
    assert_eq!(closures.len(), 2);
    assert!(closures[0]["resolution"]["packages"].as_array().unwrap().iter().any(|p| p["name"] == "idna"));
    assert!(closures[1]["resolution"]["packages"].as_array().unwrap().iter().any(|p| p["name"] == "zlib"));
    assert_eq!(result.pipeline_cases_passed, 1);
    let mut bad = options.clone();
    bad.output_root = root.join("rejected");
    bad.pipeline_cases[0].expected_output = json!({"value":0});
    assert!(compose_verified_polyglot_with_dependencies(&bad, &requests).is_err());
    assert!(!bad.output_root.exists());
    assert_eq!(fs::read_to_string(target.join("README.md")).unwrap(), "untouched");
}
