//! Native reviewed upstream construction. Model proposals cannot set execution
//! paths, archive pins, independent contract tests, or expected outputs.
use crate::{CompositionModel, compose_interface_batch};
use composer_integration::ContractBatchOptions;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReviewedConstruction {
    pub requirement: String,
    pub contracts: BTreeMap<String, PathBuf>,
    pub target: PathBuf,
    pub inventory: PathBuf,
    pub registry_cache: PathBuf,
    pub license_reviewed: bool,
    pub package: String,
    pub outputs: Value,
    pub rust_image: String,
}
pub(crate) fn stage_reviewed_construction(
    model: &dyn CompositionModel,
    request: &ReviewedConstruction,
    acceptance: &Value,
    stage: &Path,
) -> Result<Value, String> {
    if !request.license_reviewed || !(2..=5).contains(&request.contracts.len()) {
        return Err("reviewed inventory and complete independent contracts required".into());
    }
    let output = stage.join("reviewed-rust");
    let options = ContractBatchOptions {
        target: request.target.clone(),
        output: output.clone(),
        inventory: request.inventory.clone(),
        registry_cache: request.registry_cache.clone(),
        license_reviewed: true,
        plan: PathBuf::new(),
        excluded_owners: vec![],
        target_member: None,
        git_cache: None,
        semantic_model: None,
        semantic_reranker: None,
        semantic_source_context: false,
        reviewed_stage_candidates: Default::default(),
    };
    let result =
        compose_interface_batch(model, &request.requirement, &request.contracts, &options)?;
    let proof_path = output.join("composer-contract-batch-evidence.json");
    let meta = fs::symlink_metadata(&proof_path).map_err(|e| e.to_string())?;
    if !meta.is_file() || meta.file_type().is_symlink() || meta.len() > 16 * 1024 * 1024 {
        return Err("invalid batch proof".into());
    }
    let proof: Value = serde_json::from_slice(&fs::read(&proof_path).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    if proof["completed"] != true
        || proof["integrations_verified"] != json!(request.contracts.len())
    {
        return Err("incomplete reviewed batch".into());
    }
    // Use the existing compiler and checksum-pinned offline runner, embedded
    // at compile time. Only fixed verifier code executes outside Docker.
    let script = [
        include_str!("../../../scripts/compile_reviewed_transport.py"),
        include_str!("../../../scripts/run_reviewed_rust_batch.py"),
        include_str!("verify_reviewed_construction.py"),
    ]
    .iter()
    .map(|s| s.trim_start_matches('\u{feff}'))
    .collect::<Vec<_>>()
    .join("\n");
    let payload=serde_json::to_vec(&json!({"package":request.package,"outputs":request.outputs,
        "cache":request.registry_cache,"inventory":request.inventory,"image":request.rust_image,"acceptance":acceptance})).map_err(|e|e.to_string())?;
    if payload.len() > 1024 * 1024 {
        return Err("reviewed acceptance exceeds bound".into());
    }
    let mut child = Command::new("python")
        .args(["-I", "-B", "-c", &script])
        .arg(&output)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    if let Err(e) = child
        .stdin
        .take()
        .ok_or("missing verifier stdin")?
        .write_all(&payload)
    {
        let _ = child.kill();
        let _ = child.wait();
        return Err(e.to_string());
    }
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(format!(
            "reviewed transport acceptance failed: {}",
            String::from_utf8_lossy(&out.stderr)
                .chars()
                .take(2000)
                .collect::<String>()
        ));
    }
    if out.stdout.len() > 65536 {
        return Err("transport proof exceeds bound".into());
    }
    let runtime: Value = serde_json::from_slice(&out.stdout).map_err(|e| e.to_string())?;
    if runtime["independent_records_verified"] != true {
        return Err("missing transport evidence".into());
    }
    Ok(
        json!({"component_assembly":result,"transport":runtime,"scope":"reviewed Rust component library and generated typed transport; no downstream application integration"}),
    )
}
