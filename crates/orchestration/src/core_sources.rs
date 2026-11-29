//! Source-only acquisition for imported Core blueprints. The existing native
//! inspection engine remains the sole implementation of Git acquisition.
use crate::{DecisionBinding, EngineEvidence, executor::execute_binding, import_core_plan};
use composer_repository::GitHubRepository;
use serde::Serialize;
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

#[derive(Debug, Serialize)]
pub struct CoreSourceAttempt {
    pub capability_id: String,
    pub repository_url: String,
    pub requested_revision: String,
    pub evidence: Option<EngineEvidence>,
    pub failure: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct CoreSourceReport {
    pub source_sha256: String,
    pub attempts: Vec<CoreSourceAttempt>,
    pub acquired_capabilities: Vec<String>,
    pub unresolved_capabilities: Vec<String>,
    pub unresolved_native_bindings: usize,
    pub application_verified: bool,
    pub license_reviewed: bool,
}

fn candidate(
    repo: &Value,
    licenses: &BTreeSet<&str>,
    allow_head: bool,
) -> Result<(String, String, Option<String>), String> {
    let url = repo["url"].as_str().ok_or("missing repository URL")?;
    let parsed = GitHubRepository::parse(url).map_err(|e| e.to_string())?;
    let license = repo["license_spdx"]
        .as_str()
        .ok_or("missing claimed license")?;
    if !licenses.contains(license) || repo["archived"].as_bool() == Some(true) {
        return Err("candidate is archived or its claimed license is not allowed".into());
    }
    let revision = repo["pinned_revision"].as_str().ok_or("missing revision")?;
    let exact = revision.len() == 40 && revision.bytes().all(|b| b.is_ascii_hexdigit());
    let pin = if exact {
        Some(revision.to_ascii_lowercase())
    } else if allow_head && revision == "latest-release" {
        None
    } else {
        return Err(
            "non-immutable revision; default HEAD resolution requires explicit opt-in".into(),
        );
    };
    Ok((parsed.clone_url, revision.to_owned(), pin))
}

/// Explicit source-only command. Does not infer architecture bindings, execute
/// upstream code, assert license review, or publish applications.
pub fn acquire_core_sources(
    bytes: &[u8],
    workspace: &Path,
    max_attempts: usize,
    allow_head: bool,
) -> Result<CoreSourceReport, String> {
    if !(1..=16).contains(&max_attempts) {
        return Err("source attempt budget must be 1-16".into());
    }
    let imported = import_core_plan(bytes)?;
    let spec = &imported.source_blueprint["spec"];
    let licenses: BTreeSet<_> = spec["constraints"]["allowed_licenses"]
        .as_array()
        .ok_or("missing license list")?
        .iter()
        .filter_map(Value::as_str)
        .collect();
    let per_cap = spec["constraints"]["max_repos_per_capability"]
        .as_u64()
        .ok_or("missing repository budget")?
        .min(16) as usize;
    let known: BTreeSet<_> = imported
        .intent
        .capabilities
        .iter()
        .map(|c| c.id.as_str())
        .collect();
    let mut recs = BTreeMap::new();
    for rec in imported.source_blueprint["recommendations"]
        .as_array()
        .ok_or("missing recommendations")?
    {
        let id = rec["capability_id"]
            .as_str()
            .ok_or("missing capability ID")?
            .replace('_', "-");
        if !known.contains(id.as_str()) || recs.insert(id, rec).is_some() {
            return Err("unknown or duplicate recommendation capability".into());
        }
        if rec.get("alternatives").is_some_and(|v| !v.is_array()) {
            return Err("invalid alternatives array".into());
        }
    }
    // Fresh, caller-selected workspace; never overwrite prior source results.
    std::fs::create_dir(workspace).map_err(|e| format!("create new source workspace: {e}"))?;
    let workspace = workspace.to_path_buf();
    let mut report = CoreSourceReport {
        source_sha256: imported.source_sha256,
        attempts: vec![],
        acquired_capabilities: vec![],
        unresolved_capabilities: vec![],
        unresolved_native_bindings: imported.unresolved_bindings.len(),
        application_verified: false,
        license_reviewed: false,
    };
    // Reuse acquired evidence for identical repository/revision requests.
    let mut cache = BTreeMap::<(String, Option<String>), EngineEvidence>::new();
    for id in imported.capability_waves.into_iter().flatten() {
        let Some(rec) = recs.get(&id) else {
            report.unresolved_capabilities.push(id);
            continue;
        };
        let mut seen = BTreeSet::new();
        let mut acquired = false;
        let choices = std::iter::once(&rec["selected_repo"])
            .chain(rec["alternatives"].as_array().into_iter().flatten())
            .take(per_cap);
        for repo in choices {
            if report.attempts.len() >= max_attempts {
                break;
            }
            let (url, revision, pin) = match candidate(repo, &licenses, allow_head) {
                Ok(v) => v,
                Err(error) => {
                    report.attempts.push(CoreSourceAttempt {
                        capability_id: id.clone(),
                        repository_url: String::new(),
                        requested_revision: String::new(),
                        evidence: None,
                        failure: Some(error),
                    });
                    continue;
                }
            };
            let key = (url.clone(), pin.clone());
            if !seen.insert(key.clone()) {
                continue;
            }
            let result = if let Some(e) = cache.get(&key) {
                Ok(e.clone())
            } else {
                execute_binding(
                    &DecisionBinding::InspectRepository {
                        repository_url: url.clone(),
                        workspace: workspace.clone(),
                        revision: pin,
                    },
                    &[],
                )
                .map_err(|e| e.message)
            };
            let (evidence, failure) = match result {
                Ok(e) => {
                    cache.insert(key, e.clone());
                    acquired = true;
                    (Some(e), None)
                }
                Err(e) => (None, Some(e)),
            };
            report.attempts.push(CoreSourceAttempt {
                capability_id: id.clone(),
                repository_url: url,
                requested_revision: revision,
                evidence,
                failure,
            });
            if acquired {
                break;
            }
        }
        if acquired {
            report.acquired_capabilities.push(id);
        } else {
            report.unresolved_capabilities.push(id);
        }
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn rejects_non_github_archived_disallowed_and_floating_candidates() {
        let licenses = BTreeSet::from(["MIT"]);
        let valid = json!({"url":"https://github.com/serde-rs/serde","license_spdx":"MIT","pinned_revision":"latest-release","archived":false});
        assert!(candidate(&valid, &licenses, false).is_err());
        assert_eq!(candidate(&valid, &licenses, true).unwrap().2, None);
        let mut v = valid.clone();
        v["url"] = json!("https://evil.example/a/b");
        assert!(candidate(&v, &licenses, true).is_err());
        v = valid.clone();
        v["license_spdx"] = json!("GPL-3.0");
        assert!(candidate(&v, &licenses, true).is_err());
        v = valid.clone();
        v["archived"] = json!(true);
        assert!(candidate(&v, &licenses, true).is_err());
        v = valid;
        v["pinned_revision"] = json!("ABCDEF0123456789ABCDEF0123456789ABCDEF01");
        assert_eq!(
            candidate(&v, &licenses, false).unwrap().2.unwrap(),
            "abcdef0123456789abcdef0123456789abcdef01"
        );
    }
}
