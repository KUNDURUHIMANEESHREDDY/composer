//! Relational bundle verification for the existing atomic scheduler.
use crate::{RelationalModel, draft_relational_application};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    io::Write,
    path::Path,
    process::{Command, Stdio},
};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RelationalBuildContract {
    pub model: RelationalModel,
    pub acceptance: Value,
}
fn hash(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
pub(crate) fn stage_verified_relational(
    root: &Path,
    contract: &RelationalBuildContract,
) -> Result<Value, String> {
    let draft = draft_relational_application(&contract.model)?;
    let payload = serde_json::to_vec(contract).map_err(|e| e.to_string())?;
    if payload.len() > 1024 * 1024 {
        return Err("relational contract exceeds 1 MiB".into());
    }
    let stage = root.join("relational-application");
    fs::create_dir(&stage).map_err(|e| e.to_string())?;
    let mut hashes = BTreeMap::new();
    for (name, source) in &draft.files {
        fs::write(stage.join(name), source).map_err(|e| e.to_string())?;
        hashes.insert(name.clone(), hash(source.as_bytes()));
    }
    // Fixed verifier is embedded at compile time. No model-supplied Python,
    // executable paths or acceptance code; independent expectations use stdin.
    let source = include_str!("../../../scripts/publish_relational.py");
    let (library, _) = source
        .split_once("\nif __name__==\"__main__\":")
        .ok_or("missing verifier boundary")?;
    let script = format!(
        "{library}\ncontract=json.load(sys.stdin)\nprint(json.dumps(verify(Path(sys.argv[1]),contract['model'],contract['acceptance'])))\n"
    );
    let mut proc = Command::new("python")
        .args(["-I", "-B", "-c", &script])
        .arg(&stage)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("relational verifier launch failed: {e}"))?;
    let write = proc
        .stdin
        .take()
        .ok_or("missing verifier stdin")?
        .write_all(&payload);
    if let Err(e) = write {
        let _ = proc.kill();
        let _ = proc.wait();
        return Err(e.to_string());
    }
    let out = proc.wait_with_output().map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err("independent relational runtime acceptance failed".into());
    }
    if out.stdout.len() > 65536 {
        return Err("relational evidence exceeds limit".into());
    }
    let proof: Value = serde_json::from_slice(&out.stdout).map_err(|e| e.to_string())?;
    if proof["all_crud_routes_exercised"] != true
        || proof["independent_database_rows_checked"] != true
    {
        return Err("incomplete relational evidence".into());
    }
    let mut observed = BTreeMap::new();
    for entry in fs::read_dir(&stage).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let meta = fs::symlink_metadata(entry.path()).map_err(|e| e.to_string())?;
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            if meta.file_attributes() & 0x400 != 0 {
                return Err("unexpected reparse point".into());
            }
        }
        if !meta.is_file() || meta.file_type().is_symlink() || meta.len() > 4 * 1024 * 1024 {
            return Err("unexpected staged file".into());
        }
        observed.insert(
            entry
                .file_name()
                .into_string()
                .map_err(|_| "invalid staged filename")?,
            hash(&fs::read(entry.path()).map_err(|e| e.to_string())?),
        );
    }
    if observed != hashes {
        return Err("relational source changed during verification".into());
    }
    let evidence = json!({"scope":"independently verified loopback relational bundle; not cross-component integration","runtime":proof,"source_sha256":hashes,"contract_sha256":hash(&payload)});
    fs::write(
        stage.join("composer-relational-evidence.json"),
        serde_json::to_vec_pretty(&evidence).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    Ok(evidence)
}
#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    pub(crate) fn fixture() -> RelationalBuildContract {
        serde_json::from_value(json!({"model":{"schema":{"tables":{"notes":{"columns":{"id":{"kind":"integer"},"label":{"kind":"text"}},"primary_key":["id"]}}}},
        "acceptance":{"cases":[
            {"path":"/api/notes/create","request":{"id":1,"label":"first"},"status":200,"response":{"id":1,"label":"first"}},
            {"path":"/api/notes/read","request":{"id":1},"status":200,"response":{"id":1,"label":"first"}},
            {"path":"/api/notes/update","request":{"id":1,"label":"next"},"status":200,"response":{"id":1,"label":"next"}},
            {"path":"/api/notes/remove","request":{"id":1},"status":200,"response":{"id":1,"deleted":true}}],"expected_rows":{"notes":[]}}})).unwrap()
    }
    #[test]
    #[ignore = "requires local Python runtime"]
    fn live_relational_scheduler_gate() {
        let root =
            std::env::temp_dir().join(format!("composer-relational-gate-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let result = (|| {
            let mut c = fixture();
            c.acceptance["cases"][1]["response"]["label"] = json!("wrong");
            assert!(stage_verified_relational(&root, &c).is_err());
            fs::remove_dir_all(root.join("relational-application")).unwrap();
            let proof = stage_verified_relational(&root, &fixture()).unwrap();
            assert_eq!(proof["runtime"]["http_cases_passed"], 4);
            assert!(
                root.join("relational-application/composer-relational-evidence.json")
                    .is_file()
            );
        })();
        fs::remove_dir_all(root).unwrap();
        result
    }
}
