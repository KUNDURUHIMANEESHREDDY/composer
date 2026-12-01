//! Bounded Python/npm registry discovery and reviewed pipeline handoff.
//! Model suggestions and registry metadata are advisory, never review authority.
use crate::{CompositionModel, assisted::retry_json, contract_draft::{clean, identifier}};
use composer_integration::{
    PolyglotComponent, PolyglotDependencyRequest, PolyglotOptions, PolyglotPipelineCase,
    compose_verified_polyglot_with_dependencies,
};
use composer_intelligence::SourceLanguage;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{collections::{BTreeMap, BTreeSet}, path::PathBuf, process::Command};

pub(crate) const SYSTEM: &str = "Infer an ordered pipeline of two to five Python or JavaScript components from the requirement. Preserve explicitly requested language and order. Return JSON stages, each with name, language (python or javascript), purpose, and package_candidates (one to three likely real unscoped package names from PyPI or npm, not module imports or URLs). Use only required stages, no code, versions, tests, paths, approval or execution claims. Return uncertainties as an empty array when the requirement is clear; otherwise explain missing facts. Package suggestions are advisory and will be looked up in the real registry.";

pub(crate) fn schema() -> Value {
    json!({"type":"object","additionalProperties":false,"required":["stages","uncertainties"],"properties":{
        "stages":{"type":"array","minItems":2,"maxItems":5,"items":{"type":"object","additionalProperties":false,
            "required":["name","language","purpose","package_candidates"],"properties":{
                "name":{"type":"string","maxLength":64},"language":{"enum":["python","javascript"]},
                "purpose":{"type":"string","maxLength":512},"package_candidates":{"type":"array","minItems":1,"maxItems":3,"items":{"type":"string","maxLength":80}}
            }}},
        "uncertainties":{"type":"array","maxItems":8,"items":{"type":"string"}}}})
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Stage {
    name: String,
    language: String,
    purpose: String,
    package_candidates: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Proposal {
    stages: Vec<Stage>,
    uncertainties: Vec<String>,
}

/// Operator-reviewed reusable capsule and exact cache identity. Not a stage mapping.
/// The existing verifier rechecks capsule bytes, dependency closure and all contracts.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReviewedPolyglotPackage {
    pub package: String,
    pub version: String,
    pub component: PolyglotComponent,
    pub cache: PathBuf,
    pub reviewed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DiscoveredPolyglotRequest {
    pub requirement: String,
    pub inventory: Vec<ReviewedPolyglotPackage>,
    pub pipeline_cases: Vec<PolyglotPipelineCase>,
    pub target_root: PathBuf,
    pub output_root: PathBuf,
    pub license_reviewed: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
struct RegistryPackage {
    name: String,
    version: String,
    ecosystem: String,
}

fn package_name(name: &str) -> bool {
    let b = name.as_bytes();
    (1..=80).contains(&b.len())
        && b.first().is_some_and(u8::is_ascii_alphanumeric)
        && b.last().is_some_and(u8::is_ascii_alphanumeric)
        && b.iter().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'-')
}

fn stable_version(version: &str) -> bool {
    let parts = version.split('.').collect::<Vec<_>>();
    (2..=4).contains(&parts.len()) && version.len() <= 32
        && parts.iter().all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
}

fn ecosystem(language: &str) -> Option<(&'static str, SourceLanguage)> {
    match language {
        "python" => Some(("python", SourceLanguage::Python)),
        "javascript" => Some(("npm", SourceLanguage::JavaScript)),
        _ => None,
    }
}

fn metadata_identity(
    data: &Value,
    registry: &str,
    name: &str,
    pin: Option<&str>,
) -> Result<RegistryPackage, String> {
    let info = if registry == "python" { &data["info"] } else { data };
    let actual = info["name"].as_str().ok_or("registry name missing")?;
    let actual = if registry == "python" {
        actual.to_ascii_lowercase().replace(['_', '.'], "-")
    } else {
        actual.to_owned()
    };
    let version = info["version"].as_str().ok_or("registry version missing")?;
    if actual != name || !stable_version(version) || pin.is_some_and(|v| v != version) {
        return Err("registry identity or exact version mismatch".into());
    }
    Ok(RegistryPackage {
        name: actual, version: version.into(), ecosystem: registry.into(),
    })
}

fn lookup_registry(registry: &str, name: &str, pin: Option<&str>) -> Result<Option<RegistryPackage>, String> {
    if !package_name(name) || pin.is_some_and(|v| !stable_version(v)) {
        return Err("invalid registry lookup identity".into());
    }
    let url = match (registry, pin) {
        ("python", None) => format!("https://pypi.org/pypi/{name}/json"),
        ("python", Some(v)) => format!("https://pypi.org/pypi/{name}/{v}/json"),
        ("npm", None) => format!("https://registry.npmjs.org/{name}/latest"),
        ("npm", Some(v)) => format!("https://registry.npmjs.org/{name}/{v}"),
        _ => return Err("unsupported registry".into()),
    };
    // No model-supplied URL, redirects, config file, shell or authentication.
    // Bounded metadata transfer; no artifact downloads or installation here.
    let out = Command::new("curl").args([
        "--disable", "--silent", "--show-error", "--proto", "=https",
        "--connect-timeout", "5", "--max-time", "20", "--max-filesize", "4194304",
        "--write-out", "\n%{http_code}", "--", &url,
    ]).output().map_err(|e| format!("registry transport unavailable: {e}"))?;
    if !out.status.success() || out.stdout.len() > 4_194_309 {
        return Err("registry metadata transport failed or exceeded bound".into());
    }
    let response = String::from_utf8(out.stdout).map_err(|_| "registry response not UTF-8")?;
    let (body, code) = response.rsplit_once('\n').ok_or("registry HTTP status missing")?;
    if code == "404" {
        return Ok(None);
    }
    if code != "200" {
        return Err(format!("registry HTTP status {code}"));
    }
    let data: Value = serde_json::from_str(body).map_err(|_| "invalid registry JSON")?;
    metadata_identity(&data, registry, name, pin).map(Some)
}

fn infer(model: &dyn CompositionModel, requirement: &str) -> Result<Vec<Stage>, String> {
    if !clean(requirement, 4096) {
        return Err("invalid requirement".into());
    }
    retry_json::<Proposal, _>(model, SYSTEM, json!({"requirement":requirement}), |p| {
        let mut ids = BTreeSet::new();
        let mut languages = BTreeSet::new();
        if !p.uncertainties.is_empty() || !(2..=5).contains(&p.stages.len()) {
            return Err("unresolved or unsupported pipeline".into());
        }
        for s in &p.stages {
            let unique = s.package_candidates.iter().collect::<BTreeSet<_>>();
            if !identifier(&s.name) || !ids.insert(s.name.to_ascii_lowercase())
                || !clean(&s.purpose, 512) || ecosystem(&s.language).is_none()
                || !(1..=3).contains(&s.package_candidates.len())
                || unique.len() != s.package_candidates.len()
                || s.package_candidates.iter().any(|n| !package_name(n))
            {
                return Err("invalid stage or package suggestions".into());
            }
            languages.insert(s.language.as_str());
        }
        if languages.len() != 2 {
            return Err("this bounded pipeline requires Python and JavaScript".into());
        }
        Ok(p.stages)
    })
}

fn prepare(
    model: &dyn CompositionModel,
    request: &DiscoveredPolyglotRequest,
    lookup: impl Fn(&str, &str, Option<&str>) -> Result<Option<RegistryPackage>, String>,
) -> Result<(PolyglotOptions, Vec<PolyglotDependencyRequest>, Value), String> {
    if !request.license_reviewed || !(2..=32).contains(&request.inventory.len())
        || !(1..=32).contains(&request.pipeline_cases.len())
        || std::fs::symlink_metadata(&request.output_root).is_ok()
    {
        return Err("reviewed inventory, fresh output and independent pipeline cases required".into());
    }
    let mut keys = BTreeSet::new();
    for entry in &request.inventory {
        if !entry.reviewed || !package_name(&entry.package) || !stable_version(&entry.version)
            || entry.component.contract_cases.is_empty()
            || entry.component.contract_cases.len() > 32
            || !matches!(entry.component.language, SourceLanguage::Python | SourceLanguage::JavaScript)
            || !keys.insert((format!("{:?}",entry.component.language), &entry.package))
        {
            return Err("invalid or ambiguous reviewed inventory entry".into());
        }
    }
    let stages = infer(model, &request.requirement)?;
    let mut components = Vec::new();
    let mut dependencies = Vec::new();
    let mut discovery = Vec::new();
    let mut used = BTreeSet::new();
    for (i, stage) in stages.iter().enumerate() {
        let (registry, language) = ecosystem(&stage.language).ok_or("unsupported language")?;
        let mut observed = Vec::new();
        let mut choice = None;
        for name in &stage.package_candidates {
            let Some(found) = lookup(registry, name, None)? else { continue };
            if found.name != *name || found.ecosystem != registry {
                return Err("registry discovery identity mismatch".into());
            }
            observed.push(found);
            let Some(entry) = request.inventory.iter().find(|e| {
                e.package == *name && e.component.language == language
            }) else { continue };
            if used.contains(&(stage.language.clone(), name.clone())) {
                continue;
            }
            let pin = lookup(registry, name, Some(&entry.version))?
                .ok_or("reviewed release missing from registry")?;
            if pin.name != *name || pin.version != entry.version || pin.ecosystem != registry {
                return Err("reviewed release metadata mismatch".into());
            }
            choice = Some((entry, pin));
            break;
        }
        let (entry, pin) = choice.ok_or_else(|| format!("no discovered reviewed package for {}", stage.name))?;
        used.insert((stage.language.clone(), entry.package.clone()));
        components.push(entry.component.clone());
        let constraint = if registry == "python" { format!("=={}", entry.version) } else { entry.version.clone() };
        dependencies.push(PolyglotDependencyRequest {
            component_index: i, ecosystem: registry.into(),
            requirements: BTreeMap::from([(entry.package.clone(), constraint)]),
            cache: entry.cache.clone(), reviewed_local_cache: true,
        });
        discovery.push(json!({"stage":stage,"registry_hits":observed,"selected_release":pin,
            "reviewed_inventory_match":true,"metadata_is_execution_proof":false}));
    }
    let options = PolyglotOptions {
        components, pipeline_cases: request.pipeline_cases.clone(),
        target_root: request.target_root.clone(), output_root: request.output_root.clone(),
        license_reviewed: true,
    };
    Ok((options, dependencies, json!({"stages":discovery,"execution_authorized":false,"independently_verified":false})))
}

/// Execute only the reviewed matches via Composer's existing dependency-aware
/// pipeline. The model cannot create capsules, review permissions or oracles.
pub fn compose_discovered_polyglot(
    model: &dyn CompositionModel,
    request: &DiscoveredPolyglotRequest,
) -> Result<Value, String> {
    let (options, dependencies, discovery) = prepare(model, request, lookup_registry)?;
    let verified = compose_verified_polyglot_with_dependencies(&options, &dependencies)
        .map_err(|e| e.to_string())?;
    if verified.pipeline_cases_passed != request.pipeline_cases.len() {
        return Err("incomplete independent pipeline verification".into());
    }
    Ok(json!({"discovery":discovery,"verification":verified,
        "scope":"Python/npm metadata discovery and reviewed capsule assembly; adapter generation and general architecture are not verified"}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use composer_integration::PolyglotContractCase;

    struct Model;
    impl CompositionModel for Model {
        fn complete(&self, system: &str, input: &Value) -> Result<String, String> {
            assert_eq!(system, SYSTEM);
            assert_eq!(input["input"], json!({"requirement":"Normalize a label in Python, then classify its length in JavaScript."}));
            Ok(json!({"stages":[
                {"name":"normalize","language":"python","purpose":"normalize labels","package_candidates":["unknown-package","idna"]},
                {"name":"classify","language":"javascript","purpose":"classify parity","package_candidates":["is-odd"]}
            ],"uncertainties":[]}).to_string())
        }
    }
    fn request() -> DiscoveredPolyglotRequest {
        let entry = |package: &str, version: &str, language, file: &str| ReviewedPolyglotPackage {
            package: package.into(), version: version.into(),
            component: PolyglotComponent {
                capsule_root: PathBuf::from(package), language, entrypoint: file.into(),
                runtime_image_id: format!("sha256:{}", "a".repeat(64)),
                contract_cases: vec![PolyglotContractCase { input: json!({"value":1}), expected_output: json!({"value":2}) }],
            },
            cache: PathBuf::from("review-cache"), reviewed: true,
        };
        DiscoveredPolyglotRequest {
            requirement: "Normalize a label in Python, then classify its length in JavaScript.".into(),
            // Deliberately reversed inventory: stage order is inferred.
            inventory: vec![entry("is-odd", "3.0.1", SourceLanguage::JavaScript, "main.js"),
                entry("idna", "3.11", SourceLanguage::Python, "main.py")],
            pipeline_cases: vec![PolyglotPipelineCase { input:json!({"value":"test"}), expected_output:json!({"value":false}) }],
            target_root: PathBuf::from("unused-target"), output_root: PathBuf::from("unused-polyglot-discovery-output"),
            license_reviewed:true,
        }
    }
    fn fixture(registry: &str, name: &str, pin: Option<&str>) -> Result<Option<RegistryPackage>, String> {
        if name=="unknown-package" { return Ok(None); }
        Ok(Some(RegistryPackage{name:name.into(), version:pin.unwrap_or("9.9.9").into(), ecosystem:registry.into()}))
    }

    #[test]
    fn discovery_selects_reviewed_packages_in_inferred_order() {
        let r = request();
        let (options, deps, report) = prepare(&Model, &r, fixture).unwrap();
        assert_eq!(options.components[0].language, SourceLanguage::Python);
        assert_eq!(options.components[1].language, SourceLanguage::JavaScript);
        assert_eq!(deps[0].requirements["idna"], "==3.11");
        assert_eq!(deps[1].requirements["is-odd"], "3.0.1");
        assert_eq!(report["stages"][0]["selected_release"]["version"],"3.11");
        assert_eq!(report["execution_authorized"],false);
        assert_eq!(options.pipeline_cases[0].expected_output,r.pipeline_cases[0].expected_output);
    }

    #[test]
    fn refuses_unreviewed_ambiguous_or_mismatched_releases() {
        let mut r = request();
        r.license_reviewed=false;
        assert!(prepare(&Model,&r,fixture).is_err());
        r.license_reviewed=true;
        r.inventory.push(r.inventory[0].clone());
        assert!(prepare(&Model,&r,fixture).is_err());
        r.inventory.pop();
        r.inventory[0].reviewed=false;
        assert!(prepare(&Model,&r,fixture).is_err());
        r.inventory[0].reviewed=true;
        assert!(prepare(&Model,&r,|registry,name,_| fixture(registry,name,Some("0.0.1"))).is_err());
        assert!(prepare(&Model,&r,|_,_,_| Ok(None)).is_err());
        assert!(!package_name("../evil") && !package_name("@scope/pkg"));
        assert!(metadata_identity(&json!({"name":"wrong","version":"3.0.1"}),"npm","is-odd",Some("3.0.1")).is_err());
    }

    #[test]
    #[ignore = "requires public PyPI and npm registry metadata"]
    fn live_registry_identity_lookup() {
        assert_eq!(lookup_registry("python","idna",Some("3.11")).unwrap().unwrap().version,"3.11");
        assert_eq!(lookup_registry("npm","is-odd",Some("3.0.1")).unwrap().unwrap().version,"3.0.1");
    }
    #[test]
    #[ignore = "requires pinned real model, reviewed caches and engine image"]
    fn live_real_model_polyglot_discovery() {
        use composer_intelligence::{analyze_repository, create_feature_capsule, CapsuleOptions};
        use std::{fs, time::{SystemTime, UNIX_EPOCH}};
        use crate::{HttpCompositionModel, ModelProvider};
        let root = std::env::temp_dir().join(format!("composer-live-discovered-polyglot-{}-{}",std::process::id(),SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()));
        fs::create_dir(&root).unwrap();
        struct Cleanup(PathBuf);
        impl Drop for Cleanup { fn drop(&mut self) { let _=std::fs::remove_dir_all(&self.0); } }
        let _cleanup=Cleanup(root.clone());
        let target=root.join("target");
        fs::create_dir(&target).unwrap();
        fs::write(target.join("README.md"),"original").unwrap();
        let make = |id:&str, language, entry:&str, source:&str, seed:&str, input, expected_output| {
            let src=root.join(format!("{id}-source"));
            fs::create_dir(&src).unwrap();
            fs::write(src.join(entry),source).unwrap();
            fs::write(src.join("LICENSE-MIT"),include_str!("../../../LICENSE-MIT")).unwrap();
            let graph=analyze_repository(&src).unwrap();
            let symbol=graph.symbols.iter().find(|s|s.name==seed).unwrap();
            let capsule=root.join(id);
            create_feature_capsule(&graph,&CapsuleOptions{capability_id:id.into(),description:"Reviewed reusable domain-label component".into(),seed_symbol_ids:vec![symbol.id.clone()],output_dir:capsule.clone()}).unwrap();
            PolyglotComponent{capsule_root:capsule,language,entrypoint:entry.into(),
                runtime_image_id:std::env::var("COMPOSER_ENGINE_IMAGE_ID").unwrap(),
                contract_cases:vec![PolyglotContractCase{input,expected_output}]}
        };
        let normalize=make("normalize-label",SourceLanguage::Python,"main.py",
            "import json,sys,idna\ndef normalize(v):\n    return len(idna.encode(v))\nprint(json.dumps({'value':normalize(json.load(sys.stdin)['value'])}))\n",
            "normalize",json!({"value":"bücher"}),json!({"value":13}));
        let classify=make("classify-length",SourceLanguage::JavaScript,"main.js",
            "const fs=require('node:fs'); const odd=require('is-odd'); function classify(n){ return odd(n); } const v=JSON.parse(fs.readFileSync(0,'utf8')); console.log(JSON.stringify({value:classify(v.value)}));\n",
            "classify",json!({"value":13}),json!({"value":true}));
        let decoy=make("is-number-check",SourceLanguage::JavaScript,"main.js",
            "const fs=require('node:fs'); const numeric=require('is-number'); function check(n){ return numeric(n); } const v=JSON.parse(fs.readFileSync(0,'utf8')); console.log(JSON.stringify({value:check(v.value)}));\n",
            "check",json!({"value":13}),json!({"value":true}));
        let npm_cache=PathBuf::from(std::env::var_os("COMPOSER_IS_ODD_NPM_CACHE").unwrap());
        let request=DiscoveredPolyglotRequest {
            requirement:"Build a two-stage application. In Python, convert an international domain label to its IDNA ASCII representation and return its byte length. Then in JavaScript, use a reusable npm library to return whether that integer length is odd.".into(),
            inventory:vec![
                ReviewedPolyglotPackage{package:"is-number".into(),version:"6.0.0".into(),component:decoy,cache:npm_cache.clone(),reviewed:true},
                ReviewedPolyglotPackage{package:"is-odd".into(),version:"3.0.1".into(),component:classify,cache:npm_cache,reviewed:true},
                ReviewedPolyglotPackage{package:"idna".into(),version:"3.11".into(),component:normalize,cache:PathBuf::from(std::env::var_os("COMPOSER_IDNA_WHEELHOUSE").unwrap()),reviewed:true},
            ],
            pipeline_cases:vec![
                PolyglotPipelineCase{input:json!({"value":"bücher"}),expected_output:json!({"value":true})},
                PolyglotPipelineCase{input:json!({"value":"test"}),expected_output:json!({"value":false})},
                PolyglotPipelineCase{input:json!({"value":"example"}),expected_output:json!({"value":true})},
            ],
            target_root:target.clone(),output_root:root.join("published"),license_reviewed:true,
        };
        let model=HttpCompositionModel{provider:ModelProvider::Ollama,model:"qwen2.5:3b-instruct".into()};
        let proof=compose_discovered_polyglot(&model,&request).unwrap();
        assert_eq!(proof["verification"]["pipeline_cases_passed"],3);
        let stages=proof["discovery"]["stages"].as_array().unwrap();
        assert_eq!(stages.len(),2);
        assert_eq!(stages[0]["selected_release"]["name"],"idna");
        assert_eq!(stages[1]["selected_release"]["name"],"is-odd");
        assert!(request.output_root.is_dir());
        assert_eq!(fs::read_to_string(target.join("README.md")).unwrap(),"original");
        println!("PASS real-model package selection and Python/JavaScript construction: {}",proof);
    }

}
