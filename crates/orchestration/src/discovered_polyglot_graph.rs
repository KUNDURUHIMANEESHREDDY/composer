//! Discover reviewed process components without a prebuilt component catalog.
//! Discovery is read-only; exact source approvals and independent behavioral
//! contracts are required before isolated execution.
use crate::{CompositionModel, ReviewedProcessInterface};
use composer_integration::{
    PolyglotComponent, PolyglotContractCase, PolyglotOptions, PolyglotPipelineCase,
    ProcessGitCandidate, discover_npm_process_git, discover_public_process_git,
    discover_pypi_process_git, verify_capsule,
};
use composer_intelligence::{
    CapsuleOptions, SourceLanguage, SymbolKind, analyze_repository, create_feature_capsule,
};
use composer_repository::{GitHubRepository, acquire_and_inspect_revision};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DiscoverySlot {
    pub interface: ReviewedProcessInterface,
    #[serde(default)]
    pub required_language: Option<String>,
    pub contract_cases: Vec<PolyglotContractCase>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReviewedSourceApproval {
    pub repository: String,
    pub commit: String,
    pub license_reviewed: bool,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DiscoveredGraphRequest {
    pub requirement: String,
    pub slots: Vec<DiscoverySlot>,
    pub graph_cases: Vec<PolyglotPipelineCase>,
    pub target_root: PathBuf,
    pub output_root: PathBuf,
    pub python_image_id: String,
    pub node_image_id: String,
    #[serde(default)]
    pub approved_sources: Vec<ReviewedSourceApproval>,
    #[serde(default)]
    pub excluded_owners: Vec<String>,
    /// Explicit opt-in for a verified single-runtime graph, not polyglot evidence.
    #[serde(default)]
    pub allow_single_runtime: bool,
    /// Caller-reviewed offline caches; omission keeps existing pinned runtimes.
    #[serde(default)]
    pub manifest_provisioning: Option<ManifestProvisioning>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ManifestProvisioning {
    pub python_cache: PathBuf,
    pub npm_cache: PathBuf,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Choice {
    candidate_id: Option<String>,
}
struct Scratch(PathBuf);
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn normalize_repo(s: &str) -> Result<String, String> {
    Ok(GitHubRepository::parse(s)
        .map_err(|e| e.to_string())?
        .clone_url
        .to_ascii_lowercase())
}
fn valid_pin(s: &str) -> bool {
    s.len() == 40 && s.bytes().all(|b| b.is_ascii_hexdigit())
}
fn valid_image(s: &str) -> bool {
    s.len() == 71
        && s.starts_with("sha256:")
        && s[7..]
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
fn approved(c: &ProcessGitCandidate, approvals: &[ReviewedSourceApproval]) -> bool {
    let Ok(repo) = normalize_repo(&c.repository) else {
        return false;
    };
    approvals.iter().any(|a| {
        a.license_reviewed
            && valid_pin(&a.commit)
            && a.commit.eq_ignore_ascii_case(&c.commit)
            && normalize_repo(&a.repository).is_ok_and(|r| r == repo)
    })
}
fn eligible_candidates<'a>(
    pool: &'a [ProcessGitCandidate],
    approvals: &[ReviewedSourceApproval],
    used: &BTreeSet<String>,
    rejected: &BTreeSet<usize>,
) -> Vec<(usize, &'a ProcessGitCandidate)> {
    pool.iter()
        .enumerate()
        .filter(|(j, c)| {
            !rejected.contains(j)
                && approved(c, approvals)
                && normalize_repo(&c.repository).is_ok_and(|k| !used.contains(&k))
        })
        .collect()
}
fn validate_request(r: &DiscoveredGraphRequest) -> Result<(), String> {
    if !(2..=5).contains(&r.slots.len())
        || r.requirement.trim().is_empty()
        || r.requirement.len() > 8192
        || r.approved_sources.len() > 32
        || r.excluded_owners.len() > 32
    {
        return Err("invalid discovery graph request".into());
    }
    if r.approved_sources.iter().any(|a| {
        normalize_repo(&a.repository).is_err() || !valid_pin(&a.commit) || !a.license_reviewed
    }) {
        return Err("invalid source approval; exact commit and license review required".into());
    }
    if r.slots.iter().any(|s| {
        s.interface.description.trim().is_empty()
            || s.interface.description.len() > 512
            || s.required_language
                .as_deref()
                .is_some_and(|l| !matches!(l, "Python" | "JavaScript"))
    }) {
        return Err("invalid discovery slot description".into());
    }
    Ok(())
}
// Search alternatives remain bounded and derive from the model's original
// capability queries; they never name or authorize a repository themselves.
fn process_search_queries(inferred: &crate::InferredComponentQuery) -> Vec<String> {
    let mut queries = Vec::new();
    for raw in std::iter::once(&inferred.query).chain(inferred.capability.search_queries.iter()) {
        let q = raw.trim().replace('-', " ");
        if !(2..=64).contains(&q.len())
            || !q
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b' ' || b == b'_')
        {
            continue;
        }
        if !queries.iter().any(|s: &String| s.eq_ignore_ascii_case(&q)) {
            queries.push(q);
        }
        if queries.len() == 3 {
            break;
        }
    }
    queries
}
fn discover(
    provider: &dyn CompositionModel,
    r: &DiscoveredGraphRequest,
) -> Result<Vec<Vec<ProcessGitCandidate>>, String> {
    validate_request(r)?;
    let mut pools = vec![];
    for (i, slot) in r.slots.iter().enumerate() {
        provider.construction_scope(&format!("public-process-search:{i}"));
        // Search inference sees only the capability requirement, not the
        // independent cases, licenses, repository pins or expected values.
        let mut pool = vec![];
        let mut errors = 0;
        let mut seen = BTreeSet::new();
        let mut queries = if let Some(language) = slot.required_language.as_deref() {
            let language = if language == "Python" {
                "python"
            } else {
                "javascript"
            };
            let mut exact = crate::registry_polyglot::infer_graph_registry_names(
                provider,
                language,
                &slot.interface.description,
            )?;
            // Preserve the existing descriptive discovery route as a fallback.
            // An architecture inference failure must not discard exact names.
            if let Ok(inferred) =
                crate::infer_reviewed_component_query(provider, &slot.interface.description)
            {
                for q in process_search_queries(&inferred) {
                    if !exact
                        .iter()
                        .any(|name| name.replace('-', " ").eq_ignore_ascii_case(&q))
                    {
                        exact.push(q);
                    }
                }
            }
            exact
        } else {
            let inferred =
                crate::infer_reviewed_component_query(provider, &slot.interface.description)?;
            process_search_queries(&inferred)
        };
        // Predicate phrasing often corresponds to a registry utility name.
        // Derived only from an explicit requirement, never an oracle value.
        if let Some((_, predicate)) = slot
            .interface
            .description
            .to_ascii_lowercase()
            .rsplit_once(" is ")
            && (2..=24).contains(&predicate.len())
            && predicate.bytes().all(|b| b.is_ascii_alphabetic())
        {
            let q = format!("is {predicate}");
            if !queries.iter().any(|s| s.eq_ignore_ascii_case(&q)) {
                queries.insert(0, q);
            }
        }
        queries.truncate(7);
        // Registry lookup needs exact project-name hints, unlike repository
        // full-text search. Include bounded literal capability keywords, never
        // approval-list names or expected outputs, when phrase lookup fails.
        if slot.required_language.is_some() {
            let mut tokens = slot
                .interface
                .description
                .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
                .map(|s| s.to_ascii_lowercase())
                .filter(|s| {
                    (4..=40).contains(&s.len())
                        && !matches!(
                            s.as_str(),
                            "into"
                                | "with"
                                | "from"
                                | "text"
                                | "using"
                                | "python"
                                | "return"
                                | "convert"
                                | "build"
                                | "create"
                                | "check"
                                | "compute"
                                | "calculate"
                        )
                })
                .take(4)
                .collect::<Vec<_>>();
            tokens.dedup();
            for token in tokens.into_iter().rev() {
                if !queries.iter().any(|s| s.eq_ignore_ascii_case(&token)) {
                    queries.push(token);
                }
            }
            queries.truncate(8);
        }
        let accepts = |language: &str| {
            slot.required_language
                .as_deref()
                .is_none_or(|l| l == language)
        };
        for query in queries {
            let query = query.replace('-', " ");
            if accepts("Python") {
                match discover_pypi_process_git(&query, 3, &r.excluded_owners) {
                    Ok(candidates) => {
                        for c in candidates {
                            if seen.insert((
                                c.repository.to_ascii_lowercase(),
                                c.commit.clone(),
                                c.entrypoint.clone(),
                            )) {
                                pool.push(c);
                            }
                        }
                    }
                    Err(_) => errors += 1,
                }
            }
            if accepts("JavaScript") {
                match discover_npm_process_git(&query, 3, &r.excluded_owners) {
                    Ok(candidates) => {
                        for c in candidates {
                            if seen.insert((
                                c.repository.to_ascii_lowercase(),
                                c.commit.clone(),
                                c.entrypoint.clone(),
                            )) {
                                pool.push(c);
                            }
                        }
                    }
                    Err(_) => errors += 1,
                }
            }
            for lang in ["Python", "JavaScript"] {
                if !accepts(lang) {
                    continue;
                }
                match discover_public_process_git(&query, lang, 3, &r.excluded_owners) {
                    Ok(report) => {
                        for candidate in report.candidates {
                            if seen.insert((
                                candidate.repository.to_ascii_lowercase(),
                                candidate.commit.clone(),
                                candidate.entrypoint.clone(),
                            )) {
                                pool.push(candidate);
                            }
                        }
                    }
                    Err(_) => errors += 1,
                }
            }
            // Filter before deciding whether search has enough candidates.
            pool.retain(|c| {
                c.inspect_protocol().is_ok_and(|h| {
                    h.direct_json_process_hint
                        || (h.library_export_marker && !h.stdin_marker && !h.stdout_marker)
                })
            });
            // A single hit is not enough to establish a meaningful choice.
            // In the construction phase, search until an approved candidate
            // reappears or the original bounded query inventory is exhausted.
            let sufficient = if r.approved_sources.is_empty() {
                pool.len() >= 3
            } else {
                pool.iter().any(|c| approved(c, &r.approved_sources))
            };
            if sufficient {
                break;
            }
        }
        // Reject obvious script/plugin-shaped candidates unless direct JSON
        // protocol or plausible callable evidence exists. Metadata is advisory.
        pool.retain(|c| {
            c.inspect_protocol().is_ok_and(|h| {
                h.direct_json_process_hint
                    || (h.library_export_marker && !h.stdin_marker && !h.stdout_marker)
            })
        });
        if pool.is_empty() {
            return Err(format!(
                "no eligible public process metadata for slot {i}; search failures={errors}"
            ));
        }
        pools.push(pool);
    }
    Ok(pools)
}
pub fn discover_graph_component_candidates(
    provider: &dyn CompositionModel,
    r: &DiscoveredGraphRequest,
) -> Result<Value, String> {
    let pools = discover(provider, r)?;
    Ok(
        json!({"discovery_only":true,"execution_authorized":false,"behavior_verified":false,
        "source_license_review_required":true,"slots":pools.iter().enumerate().map(|(i,p)|json!({
            "slot":i,"description":r.slots[i].interface.description,"candidates":p,
            "protocol_preflight":p.iter().map(|c|json!({
                "repository":c.repository,"commit":c.commit,"entrypoint":c.entrypoint,
                "hint":c.inspect_protocol().ok(),
                "behavior_verified":false
            })).collect::<Vec<_>>()
        })).collect::<Vec<_>>(),
        "scope":"bounded public metadata and pinned source marker inspection; no source execution"}),
    )
}
fn materialize(
    provider: &dyn CompositionModel,
    c: &ProcessGitCandidate,
    slot: usize,
    root: &Path,
    r: &DiscoveredGraphRequest,
) -> Result<(PolyglotComponent, Option<Value>), String> {
    if !approved(c, &r.approved_sources) {
        return Err("source commit not independently approved".into());
    }
    let language = match c.language.as_str() {
        "Python" => SourceLanguage::Python,
        "JavaScript" => SourceLanguage::JavaScript,
        _ => return Err("unsupported process language".into()),
    };
    let entry = PathBuf::from(&c.entrypoint);
    let valid_entry = entry
        .components()
        .all(|p| matches!(p, std::path::Component::Normal(_)))
        && (entry.components().count() == 1
            || (language == SourceLanguage::Python && entry.components().count() == 2));
    if !valid_entry || SourceLanguage::from_path(&entry) != Some(language) {
        return Err("invalid process entrypoint".into());
    }
    let repo =
        acquire_and_inspect_revision(&c.repository, &root.join("checkouts"), Some(&c.commit))
            .map_err(|e| e.to_string())?;
    if !repo.commit_sha.eq_ignore_ascii_case(&c.commit) || repo.inventory_truncated {
        return Err("incomplete pinned checkout".into());
    }
    let analysis = analyze_repository(&repo.checkout_path).map_err(|e| e.to_string())?;
    if !analysis
        .files
        .iter()
        .any(|f| f.path == entry && f.language == language && !f.has_syntax_errors)
    {
        return Err("entrypoint not successfully analyzed".into());
    }
    let seeds = analysis
        .symbols
        .iter()
        .filter(|s| {
            s.file_path == entry
                && s.parent_symbol_id.is_none()
                && matches!(s.kind, SymbolKind::Function | SymbolKind::Class)
                && (language != SourceLanguage::Python || !s.name.starts_with('_'))
        })
        .map(|s| s.id.clone())
        .take(9)
        .collect::<Vec<_>>();
    if seeds.is_empty() || seeds.len() > 8 {
        return Err("entrypoint must expose 1-8 top-level function/class symbols".into());
    }
    let capsule = root.join(format!("component-{slot}"));
    create_feature_capsule(
        &analysis,
        &CapsuleOptions {
            capability_id: format!("discovered-process-{slot}"),
            description: r.slots[slot].interface.description.clone(),
            seed_symbol_ids: seeds,
            output_dir: capsule.clone(),
        },
    )
    .map_err(|e| e.to_string())?;
    let verified = verify_capsule(&capsule).map_err(|e| e.to_string())?;
    let m = &verified.manifest;
    if !m
        .source_commit_sha
        .as_deref()
        .is_some_and(|p| p.eq_ignore_ascii_case(&repo.commit_sha))
        || !m
            .source_tree_sha
            .as_deref()
            .is_some_and(|p| p.eq_ignore_ascii_case(&repo.tree_sha))
        || !m
            .source_repository_url
            .as_deref()
            .and_then(|u| normalize_repo(u).ok())
            .is_some_and(|u| normalize_repo(&c.repository).is_ok_and(|r| r == u))
        || m.license_evidence_files.is_empty()
        || !m.included_source_files.contains(&entry)
    {
        return Err("capsule provenance, license evidence or entrypoint incomplete".into());
    }
    let base = if language == SourceLanguage::Python {
        &r.python_image_id
    } else {
        &r.node_image_id
    };
    let provisioning = if let Some(config) = &r.manifest_provisioning {
        let (ecosystem, cache) = if language == SourceLanguage::Python {
            ("python", &config.python_cache)
        } else {
            ("npm", &config.npm_cache)
        };
        Some(
            composer_integration::provision_verified_manifest(
                &capsule,
                &root.join(format!("provision-{slot}")),
                ecosystem,
                cache,
                base,
            )
            .map_err(|e| e.to_string())?,
        )
    } else {
        None
    };
    let runtime = provisioning
        .as_ref()
        .and_then(|p| p["runtime_image_id"].as_str())
        .unwrap_or(base);
    if c.inspect_protocol()
        .is_ok_and(|h| !h.direct_json_process_hint && h.library_export_marker)
    {
        let symbols = analysis
            .symbols
            .iter()
            .filter(|s| {
                s.file_path == entry
                    && s.parent_symbol_id.is_none()
                    && s.kind == SymbolKind::Function
                    && (language != SourceLanguage::Python || !s.name.starts_with('_'))
            })
            .map(|s| s.name.clone())
            .collect::<Vec<_>>();
        provider.construction_scope(&format!("library-interface:{slot}"));
        let component = crate::library_process::prepare_library_process(
            provider,
            crate::library_process::LibraryProcessRequest {
                original: &capsule,
                derived: &root.join(format!("library-{slot}")),
                entry: &entry,
                language,
                symbols: &symbols,
                interface: &r.slots[slot].interface,
                runtime_image_id: runtime,
                cases: &r.slots[slot].contract_cases,
            },
        )?;
        return Ok((component, provisioning));
    }
    Ok((
        PolyglotComponent {
            capsule_root: capsule,
            language,
            entrypoint: entry,
            runtime_image_id: runtime.to_string(),
            contract_cases: r.slots[slot].contract_cases.clone(),
        },
        provisioning,
    ))
}
pub fn construct_discovered_polyglot_graph(
    provider: &dyn CompositionModel,
    r: &DiscoveredGraphRequest,
) -> Result<Value, String> {
    validate_request(r)?;
    if r.approved_sources.is_empty()
        || !valid_image(&r.python_image_id)
        || !valid_image(&r.node_image_id)
        || r.graph_cases.is_empty()
        || r.slots.iter().any(|s| s.contract_cases.is_empty())
    {
        return Err("exact approved sources, pinned runtimes and independent component/graph contracts required".into());
    }
    if !r.output_root.is_absolute() || !r.target_root.is_dir() || r.output_root.exists() {
        return Err("invalid construction destination".into());
    }
    let pools = discover(provider, r)?;
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|e| e.to_string())?
        .as_nanos();
    let root = std::env::temp_dir().join(format!(
        "composer-discovered-graph-{}-{nonce}",
        std::process::id()
    ));
    fs::create_dir(&root).map_err(|e| e.to_string())?;
    let scratch = Scratch(root);
    let mut used = BTreeSet::new();
    let mut components = vec![];
    let mut selected = vec![];
    let mut dependency_evidence = vec![];
    let mut recovery_evidence = vec![];
    for (i, pool) in pools.iter().enumerate() {
        let mut rejected = BTreeSet::new();
        let mut accepted = false;
        for attempt in 0..3 {
            let eligible = eligible_candidates(pool, &r.approved_sources, &used, &rejected);
            if eligible.is_empty() {
                break;
            }
            provider.construction_scope(&format!("public-process-selection:{i}"));
            let candidates = eligible
            .iter()
            .map(|(j, c)| {
                json!({"candidate_id":format!("candidate-{j}"),
            "description":c.description,"language":c.language,"repository":c.repository,
            "entrypoint":c.entrypoint,"protocol_hint":c.inspect_protocol().ok(),
            "builder":"reviewed JSON process; static markers are advisory, independent contracts mandatory"})
            })
            .collect::<Vec<_>>();
            let chosen = crate::assisted::retry_json::<Choice, _>(
                provider,
                crate::unified_construction::SELECT_STAGE,
                json!({"purpose":r.slots[i].interface.description,"candidates":candidates}),
                |c| match c.candidate_id {
                    None => Ok(None),
                    Some(id) => eligible
                        .iter()
                        .find(|(j, _)| id == format!("candidate-{j}"))
                        .map(|(j, c)| Some((*j, *c)))
                        .ok_or("invalid discovered candidate".into()),
                },
            )?
            .ok_or("model declined discovered candidate")?;
            let (candidate_index, chosen) = chosen;
            let attempt_root = scratch.0.join(format!("slot-{i}-attempt-{attempt}"));
            fs::create_dir(&attempt_root).map_err(|e| e.to_string())?;
            let (component, provisioning) = match materialize(provider, chosen, i, &attempt_root, r)
            {
                Ok(value) => value,
                Err(_) => {
                    rejected.insert(candidate_index);
                    recovery_evidence.push(json!({"slot":i,"attempt":attempt+1,"candidate":chosen,"stage":"materialization","outcome":"rejected"}));
                    continue;
                }
            };
            if composer_integration::preflight_verified_process_component(
                &component,
                &attempt_root.join("preflight"),
            )
            .is_err()
            {
                rejected.insert(candidate_index);
                recovery_evidence.push(json!({"slot":i,"attempt":attempt+1,"candidate":chosen,"stage":"independent_component_preflight","outcome":"rejected"}));
                continue;
            }
            recovery_evidence.push(json!({"slot":i,"attempt":attempt+1,"candidate":chosen,"stage":"independent_component_preflight","outcome":"passed"}));
            dependency_evidence.push(provisioning);
            used.insert(normalize_repo(&chosen.repository)?);
            selected.push(chosen.clone());
            components.push(component);
            accepted = true;
            break;
        }
        if !accepted {
            return Err(format!(
                "slot {i}: approved candidate recovery exhausted; rejected={}",
                rejected.len()
            ));
        }
    }
    let options = PolyglotOptions {
        components,
        pipeline_cases: r.graph_cases.clone(),
        target_root: r.target_root.clone(),
        output_root: r.output_root.clone(),
        license_reviewed: true,
    };
    let interfaces = r
        .slots
        .iter()
        .map(|s| s.interface.clone())
        .collect::<Vec<_>>();
    let discovery = json!({"selected":selected,"discovered_pools":pools,"exact_source_approvals":r.approved_sources,
        "manual_component_catalog_supplied":false,"automatic_license_clearance":false,
        "manifest_provisioning":dependency_evidence,"candidate_recovery":recovery_evidence});
    crate::inferred_polyglot_graph::construct_inferred_polyglot_graph_with_discovery(
        provider,
        &r.requirement,
        &options,
        &interfaces,
        Some(&discovery),
        r.allow_single_runtime,
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn recovery_never_reuses_rejected_or_unapproved_candidates() {
        let candidate = |name: &str| ProcessGitCandidate {
            repository: format!("https://github.com/example/{name}.git"),
            commit: "a".repeat(40),
            language: "Python".into(),
            entrypoint: "main.py".into(),
            description: "test".into(),
            declared_license: "MIT".into(),
        };
        let pool = vec![
            candidate("first"),
            candidate("second"),
            candidate("unapproved"),
        ];
        let approvals = pool[..2]
            .iter()
            .map(|c| ReviewedSourceApproval {
                repository: c.repository.clone(),
                commit: c.commit.clone(),
                license_reviewed: true,
            })
            .collect::<Vec<_>>();
        let mut rejected = BTreeSet::new();
        let mut used = BTreeSet::new();
        assert_eq!(
            eligible_candidates(&pool, &approvals, &used, &rejected)
                .iter()
                .map(|x| x.0)
                .collect::<Vec<_>>(),
            vec![0, 1]
        );
        rejected.insert(0);
        assert_eq!(
            eligible_candidates(&pool, &approvals, &used, &rejected)[0].0,
            1
        );
        used.insert(normalize_repo(&pool[1].repository).unwrap());
        assert!(eligible_candidates(&pool, &approvals, &used, &rejected).is_empty());
    }
    #[test]
    fn approvals_are_exact_and_not_model_granted() {
        let c = ProcessGitCandidate {
            repository: "https://github.com/example/project.git".into(),
            commit: "a".repeat(40),
            language: "Python".into(),
            entrypoint: "main.py".into(),
            description: "test".into(),
            declared_license: "MIT".into(),
        };
        let mut a = ReviewedSourceApproval {
            repository: "https://github.com/Example/Project".into(),
            commit: "a".repeat(40),
            license_reviewed: true,
        };
        assert!(approved(&c, &[a.clone()]));
        a.license_reviewed = false;
        assert!(!approved(&c, &[a.clone()]));
        a.license_reviewed = true;
        a.commit = "b".repeat(40);
        assert!(!approved(&c, &[a.clone()]));
        a.commit = "a".repeat(40);
        a.repository = "https://example.org/example/project".into();
        assert!(!approved(&c, &[a]));
        assert!(!approved(&c, &[]));
    }
}
