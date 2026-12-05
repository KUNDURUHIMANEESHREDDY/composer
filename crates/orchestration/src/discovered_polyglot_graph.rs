//! Discover reviewed process components without a prebuilt component catalog.
//! Discovery is read-only; exact source approvals and independent behavioral
//! contracts are required before isolated execution.
use crate::{CompositionModel, ReviewedProcessInterface};
use composer_integration::{
    DiscoveryRejections, PolyglotComponent, PolyglotContractCase, PolyglotOptions,
    PolyglotPipelineCase, ProcessGitCandidate, discover_npm_process_git_with_reviewed_tags,
    discover_public_process_git_with_rejections, discover_pypi_process_git_with_rejections,
    verify_capsule,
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
fn bound_search_purposes(
    plan: &composer_core::ArchitecturePlan,
    assignments: &std::collections::BTreeMap<String, usize>,
    slot_count: usize,
) -> Result<Vec<String>, String> {
    plan.validate().map_err(|e| e.to_string())?;
    let mut purposes = vec![None; slot_count];
    let mut count = 0;
    for node in plan
        .subsystems
        .iter()
        .filter(|n| n.id.starts_with("inferred-"))
    {
        count += 1;
        let i = assignments
            .get(&node.id)
            .ok_or("unbound inferred discovery capability")?;
        let target = purposes
            .get_mut(*i)
            .ok_or("discovery slot outside bounds")?;
        if target.is_some() || node.purpose.trim().is_empty() || node.purpose.len() > 512 {
            return Err("duplicate or invalid inferred discovery purpose".into());
        }
        *target = Some(node.purpose.clone());
    }
    if assignments.len() != count || count != slot_count {
        return Err("incomplete inferred discovery coverage".into());
    }
    purposes
        .into_iter()
        .map(|p| p.ok_or("missing discovery purpose".into()))
        .collect()
}

#[path = "discovery_diversity.rs"]
mod discovery_diversity;

#[path = "discovery_relevance.rs"]
mod discovery_relevance;

#[path = "discovery_query_recovery.rs"]
mod discovery_query_recovery;

fn rank_review_candidates(purpose: &str, pool: &mut Vec<ProcessGitCandidate>) {
    let metadata = pool
        .iter()
        .map(|c| {
            (
                c.repository.as_str(),
                c.entrypoint.as_str(),
                c.description.as_str(),
            )
        })
        .collect::<Vec<_>>();
    let indices = discovery_relevance::ranked_indices(purpose, &metadata);
    *pool = indices.into_iter().map(|i| pool[i].clone()).collect();
}

fn callable_observations(
    interface: &ReviewedProcessInterface,
    purpose: &str,
    apis: &[composer_integration::PublicUnaryApi],
) -> Vec<Value> {
    if interface.input.len() != 1 || interface.output.len() != 1 {
        return vec![];
    }
    let kind = |k| match k {
        composer_integration::ApiScalar::Text => "text",
        composer_integration::ApiScalar::Integer => "integer",
        composer_integration::ApiScalar::Boolean => "boolean",
    };
    apis.iter().take(16).map(|api| json!({
        "symbol":api.symbol, "observed_input":api.input, "observed_output":api.output,
        "type_evidence": discovery_relevance::unary_type_evidence(
            kind(interface.input[0].kind), kind(interface.output[0].kind), &api.input, &api.output),
        "callable_name_match_score":discovery_relevance::match_score(purpose,("", &api.symbol, "")),
        "behavior_verified":false
    })).collect()
}
fn callable_rank(rows: &[Value]) -> u8 {
    if rows.iter().any(|r| {
        r["type_evidence"] == "declared_compatible"
            && r["callable_name_match_score"].as_u64().unwrap_or(0) > 0
    }) {
        3
    } else if rows
        .iter()
        .any(|r| r["type_evidence"] == "declared_compatible")
    {
        2
    } else if rows.iter().any(|r| r["type_evidence"] == "unknown_type") {
        1
    } else {
        0
    }
}
fn candidate_identity(c: &ProcessGitCandidate) -> (String, String, String) {
    (
        c.repository.to_ascii_lowercase(),
        c.commit.to_ascii_lowercase(),
        c.entrypoint.clone(),
    )
}

fn discover(
    provider: &dyn CompositionModel,
    r: &DiscoveredGraphRequest,
    purposes: Option<&[String]>,
) -> Result<(Vec<Vec<ProcessGitCandidate>>, Vec<Value>), String> {
    validate_request(r)?;
    let mut pools = vec![];
    let mut diagnostics = vec![];
    for (i, slot) in r.slots.iter().enumerate() {
        let purpose = purposes
            .and_then(|p| p.get(i))
            .map(String::as_str)
            .unwrap_or(&slot.interface.description);
        provider.construction_scope(&format!("public-process-search:{i}"));
        // Search inference sees only the capability requirement, not the
        // independent cases, licenses, repository pins or expected values.
        let mut pool = vec![];
        let mut errors = 0;
        let mut pypi_counts = DiscoveryRejections::new();
        let mut github_counts = DiscoveryRejections::new();
        let mut npm_counts = DiscoveryRejections::new();
        let mut tag_hints = Vec::new();
        let mut protocol_rejected = 0usize;
        let mut callable_evidence = std::collections::BTreeMap::new();
        let advisory_unary = r.approved_sources.is_empty()
            && slot.interface.input.len() == 1
            && slot.interface.output.len() == 1;

        let mut query_count = 0usize;
        let mut seen = BTreeSet::new();
        let mut queries = if let Some(language) = slot.required_language.as_deref() {
            let language = if language == "Python" {
                "python"
            } else {
                "javascript"
            };
            let mut exact =
                crate::registry_polyglot::infer_graph_registry_names(provider, language, purpose)?;
            // Preserve the existing descriptive discovery route as a fallback.
            // An architecture inference failure must not discard exact names.
            if let Ok(inferred) = crate::infer_reviewed_component_query(provider, purpose) {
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
            let inferred = crate::infer_reviewed_component_query(provider, purpose)?;
            process_search_queries(&inferred)
        };
        // Predicate phrasing often corresponds to a registry utility name.
        // Derived only from an explicit requirement, never an oracle value.
        if let Some((_, predicate)) = purpose.to_ascii_lowercase().rsplit_once(" is ")
            && (2..=24).contains(&predicate.len())
            && predicate.bytes().all(|b| b.is_ascii_alphabetic())
        {
            let q = format!("is {predicate}");
            if !queries.iter().any(|s| s.eq_ignore_ascii_case(&q)) {
                queries.insert(0, q);
            }
        }
        if slot.required_language.is_some() {
            queries = discovery_query_recovery::recovery_queries(purpose, queries);
        } else {
            queries.truncate(7);
        }
        let accepts = |language: &str| {
            slot.required_language
                .as_deref()
                .is_none_or(|l| l == language)
        };
        for query in queries {
            query_count += 1;
            let query = query.replace('-', " ");
            if accepts("Python") {
                match discover_pypi_process_git_with_rejections(
                    &query,
                    3,
                    &r.excluded_owners,
                    &mut pypi_counts,
                ) {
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
                match discover_npm_process_git_with_reviewed_tags(
                    &query,
                    3,
                    &r.excluded_owners,
                    &mut npm_counts,
                    &|repo, pin| {
                        r.approved_sources.iter().any(|a| {
                            a.license_reviewed
                                && valid_pin(&a.commit)
                                && a.commit.eq_ignore_ascii_case(pin)
                                && normalize_repo(&a.repository)
                                    .ok()
                                    .zip(normalize_repo(repo).ok())
                                    .is_some_and(|(a, b)| a == b)
                        })
                    },
                    &mut tag_hints,
                ) {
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
                match discover_public_process_git_with_rejections(
                    &query,
                    lang,
                    3,
                    &r.excluded_owners,
                    &mut github_counts,
                ) {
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
            let before = pool.len();
            pool.retain(|c| {
                c.inspect_protocol().is_ok_and(|h| {
                    if advisory_unary {
                        callable_evidence.insert(
                            candidate_identity(c),
                            callable_observations(&slot.interface, purpose, &h.unary_apis),
                        );
                    }
                    h.direct_json_process_hint
                        || (h.library_export_marker && !h.stdin_marker && !h.stdout_marker)
                })
            });
            protocol_rejected += before - pool.len();
            // A single hit is not enough to establish a meaningful choice.
            // In the construction phase, search until an approved candidate
            // reappears or the original bounded query inventory is exhausted.
            let sufficient = if r.approved_sources.is_empty() {
                let repositories = pool
                    .iter()
                    .filter(|c| {
                        discovery_relevance::match_score(
                            purpose,
                            (&c.repository, &c.entrypoint, &c.description),
                        ) > 0
                            && (!advisory_unary
                                || callable_evidence
                                    .get(&candidate_identity(c))
                                    .is_some_and(|rows| callable_rank(rows) >= 2))
                    })
                    .filter_map(|c| normalize_repo(&c.repository).ok())
                    .collect::<Vec<_>>();
                discovery_diversity::enough_distinct_repositories(
                    repositories.iter().map(String::as_str),
                )
            } else {
                pool.iter().any(|c| approved(c, &r.approved_sources))
            };
            if sufficient {
                break;
            }
        }
        // Reject obvious script/plugin-shaped candidates unless direct JSON
        // protocol or plausible callable evidence exists. Metadata is advisory.
        let before = pool.len();
        pool.retain(|c| {
            c.inspect_protocol().is_ok_and(|h| {
                if advisory_unary {
                    callable_evidence.insert(
                        candidate_identity(c),
                        callable_observations(&slot.interface, purpose, &h.unary_apis),
                    );
                }
                h.direct_json_process_hint
                    || (h.library_export_marker && !h.stdin_marker && !h.stdout_marker)
            })
        });
        protocol_rejected += before - pool.len();
        if r.approved_sources.is_empty() {
            rank_review_candidates(purpose, &mut pool);
            if advisory_unary {
                pool.sort_by_key(|c| {
                    std::cmp::Reverse(callable_evidence.get(&candidate_identity(c)).map_or(
                        (0, 0),
                        |rows| {
                            discovery_relevance::callable_review_priority(rows.iter().map(|r| {
                                (
                                    r["type_evidence"].as_str().unwrap_or(""),
                                    r["callable_name_match_score"].as_u64().unwrap_or(0),
                                )
                            }))
                        },
                    ))
                });
            }
        }
        let relevance_evidence = pool
            .iter()
            .map(|c| {
                json!({
                    "repository":c.repository, "commit":c.commit,"entrypoint":c.entrypoint,
                    "metadata_match_score":discovery_relevance::match_score(purpose,
                        (&c.repository, &c.entrypoint, &c.description)),
                    "callable_observations":callable_evidence.get(&candidate_identity(c)),
                    "declared_type_shortlist":advisory_unary && callable_evidence.get(&candidate_identity(c))
                        .is_some_and(|rows|callable_rank(rows)>=2),
                    "behavior_verified":false
                })
            })
            .collect::<Vec<_>>();
        diagnostics.push(
            json!({"slot":i,"queries_attempted":query_count,"search_failures":errors,
            "pypi_rejections":pypi_counts,"github_rejections":github_counts,"npm_rejections":npm_counts,"npm_release_tag_review_hints":tag_hints,"semantic_rejections":0,"ranking_method":if advisory_unary {"ast_unary_type_evidence_then_metadata_overlap"} else {"bounded_metadata_term_overlap"},"ranking_evidence":relevance_evidence,
            "graph_protocol_rejections":protocol_rejected,"eligible_candidates":pool.len(),"distinct_repositories":pool.iter().filter_map(|c| normalize_repo(&c.repository).ok()).collect::<BTreeSet<_>>().len()}),
        );
        if pool.is_empty() {
            return Err(format!(
                "no eligible public process metadata for slot {i}; search failures={errors}; discovery_diagnostics={}",
                json!(diagnostics)
            ));
        }
        pools.push(pool);
    }
    Ok((pools, diagnostics))
}
pub fn discover_graph_component_candidates(
    provider: &dyn CompositionModel,
    r: &DiscoveredGraphRequest,
) -> Result<Value, String> {
    let (pools, diagnostics) = discover(provider, r, None)?;
    Ok(
        json!({"discovery_only":true,"execution_authorized":false,"behavior_verified":false,
        "source_license_review_required":true,"discovery_diagnostics":diagnostics,"slots":pools.iter().enumerate().map(|(i,p)|json!({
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
// Project only caller-authored graph oracles into component contracts. Never
// infer expected values from the model or from the candidate's own outputs.
fn candidate_preflight_cases(
    slot: &DiscoverySlot,
    node: &composer_integration::PolyglotGraphNode,
    graph_cases: &[PolyglotPipelineCase],
) -> Result<Vec<PolyglotContractCase>, String> {
    // Match the isolated component runner's contract budget; refuse overflow.
    const MAX_CASES: usize = 32;
    if slot.contract_cases.len() > MAX_CASES || graph_cases.len() > MAX_CASES {
        return Err("candidate preflight contract budget exceeded".into());
    }
    let mut cases: Vec<PolyglotContractCase> = Vec::new();
    let mut add = |case: PolyglotContractCase| -> Result<(), String> {
        crate::inferred_polyglot_graph::shape(&case.input, &slot.interface.input)?;
        crate::inferred_polyglot_graph::shape(&case.expected_output, &slot.interface.output)?;
        if let Some(existing) = cases.iter().find(|c| c.input == case.input) {
            if existing.expected_output != case.expected_output {
                return Err("conflicting independent candidate contracts".into());
            }
            return Ok(());
        }
        if cases.len() >= MAX_CASES {
            return Err("candidate preflight contract budget exceeded".into());
        }
        cases.push(case);
        Ok(())
    };
    for case in &slot.contract_cases {
        add(case.clone())?;
    }
    let key = node.component.to_string();
    for case in graph_cases {
        let expected_output = case
            .expected_output
            .get(&key)
            .ok_or("missing independent node output")?
            .clone();
        let input = if node.depends_on.is_empty() {
            case.input
                .get(&key)
                .ok_or("missing independent root input")?
                .clone()
        } else {
            let mut fields = serde_json::Map::new();
            for field in &node.fields {
                let value = case
                    .expected_output
                    .get(field.predecessor.to_string())
                    .and_then(|v| v.get(&field.field))
                    .ok_or("missing independent predecessor field")?
                    .clone();
                if fields.insert(field.target.clone(), value).is_some() {
                    return Err("duplicate independent input binding".into());
                }
            }
            Value::Object(fields)
        };
        add(PolyglotContractCase {
            input,
            expected_output,
        })?;
    }
    Ok(cases)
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
    let parent = r
        .output_root
        .parent()
        .ok_or("missing output parent")?
        .canonicalize()
        .map_err(|e| e.to_string())?;
    let destination = parent.join(r.output_root.file_name().ok_or("missing output name")?);
    let target = r.target_root.canonicalize().map_err(|e| e.to_string())?;
    if destination.starts_with(&target) || target.starts_with(&destination) {
        return Err("construction output overlaps reviewed target".into());
    }
    let interfaces = r
        .slots
        .iter()
        .map(|s| s.interface.clone())
        .collect::<Vec<_>>();
    crate::inferred_polyglot_graph::validate_interfaces(&interfaces)?;
    for slot in &r.slots {
        for case in &slot.contract_cases {
            crate::inferred_polyglot_graph::shape(&case.input, &slot.interface.input)?;
            crate::inferred_polyglot_graph::shape(&case.expected_output, &slot.interface.output)?;
        }
    }
    let acceptance = json!({"component_cases":r.slots.iter().map(|s| &s.contract_cases).collect::<Vec<_>>(),
        "graph_cases":r.graph_cases});
    crate::native_construction::construct_native(
        provider,
        &r.requirement,
        &acceptance,
        &destination,
        "inferred-polyglot-graph",
        "polyglot-graph-model.json",
        |stage, plan| {
            let (graph, assignments) =
                crate::inferred_polyglot_graph::bind_graph(provider, plan, &interfaces)?;
            crate::inferred_polyglot_graph::validate_oracles(&r.graph_cases, &interfaces, &graph)?;
            // Reject conflicting/missing oracles before discovery or source acquisition.
            let preflight_cases = r
                .slots
                .iter()
                .enumerate()
                .map(|(i, slot)| {
                    let node = graph
                        .iter()
                        .find(|node| node.component == i)
                        .ok_or("missing graph node")?;
                    candidate_preflight_cases(slot, node, &r.graph_cases)
                })
                .collect::<Result<Vec<_>, String>>()?;
            let purposes = bound_search_purposes(plan, &assignments, r.slots.len())?;
            let (pools, diagnostics) = discover(provider, r, Some(&purposes))?;
            let root = stage.join("discovery-work");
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
                    let (component, provisioning) = match materialize(
                        provider,
                        chosen,
                        i,
                        &attempt_root,
                        r,
                    ) {
                        Ok(value) => value,
                        Err(_) => {
                            rejected.insert(candidate_index);
                            recovery_evidence.push(json!({"slot":i,"attempt":attempt+1,"candidate":chosen,"stage":"materialization","outcome":"rejected"}));
                            continue;
                        }
                    };
                    let mut preflight_component = component.clone();
                    preflight_component.contract_cases = preflight_cases[i].clone();
                    if composer_integration::preflight_verified_process_component(
                        &preflight_component,
                        &attempt_root.join("preflight"),
                    )
                    .is_err()
                    {
                        rejected.insert(candidate_index);
                        recovery_evidence.push(json!({"slot":i,"attempt":attempt+1,"candidate":chosen,"stage":"independent_component_preflight","contract_cases_required":preflight_cases[i].len(),"outcome":"rejected"}));
                        continue;
                    }
                    recovery_evidence.push(json!({"slot":i,"attempt":attempt+1,"candidate":chosen,"stage":"independent_component_preflight","contract_cases_required":preflight_cases[i].len(),"outcome":"passed"}));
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
            let discovery = json!({"selected":selected,"discovered_pools":pools,"exact_source_approvals":r.approved_sources,
        "manual_component_catalog_supplied":false,"automatic_license_clearance":false,
        "manifest_provisioning":dependency_evidence,"candidate_recovery":recovery_evidence,
        "architecture_bound_before_discovery":true,"discovery_purposes":purposes,"discovery_diagnostics":diagnostics});
            let proof = crate::inferred_polyglot_graph::stage_bound_graph(
                stage,
                &options,
                &interfaces,
                &graph,
                &assignments,
                Some(&discovery),
                r.allow_single_runtime,
            )?;
            // The publication bundle must never include acquired source/cache workspaces.
            fs::remove_dir_all(&scratch.0).map_err(|e| e.to_string())?;
            Ok(proof)
        },
    )
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn candidate_preflight_covers_independent_graph_edge_cases() {
        let slot: DiscoverySlot = serde_json::from_value(json!({
            "interface":{"description":"Classify an integer",
                "input":[{"name":"number","kind":"integer","description":"input integer"}],
                "output":[{"name":"even","kind":"boolean","description":"even parity"}]},
            "contract_cases":[{"input":{"number":4},"expected_output":{"even":true}}]
        }))
        .unwrap();
        let node = composer_integration::PolyglotGraphNode {
            component: 1,
            depends_on: vec![0],
            fields: vec![composer_integration::GraphField {
                predecessor: 0,
                field: "count".into(),
                target: "number".into(),
            }],
        };
        let graph_cases = vec![
            PolyglotPipelineCase {
                input: json!({"0":{"text":"four"}}),
                expected_output: json!({"0":{"count":4},"1":{"even":true}}),
            },
            PolyglotPipelineCase {
                input: json!({"0":{"text":""}}),
                expected_output: json!({"0":{"count":0},"1":{"even":true}}),
            },
            PolyglotPipelineCase {
                input: json!({"0":{"text":"negative"}}),
                expected_output: json!({"0":{"count":-3},"1":{"even":false}}),
            },
        ];
        let cases = candidate_preflight_cases(&slot, &node, &graph_cases).unwrap();
        assert_eq!(cases.len(), 3);
        assert_eq!(cases[1].input, json!({"number":0}));
        assert_eq!(cases[1].expected_output, json!({"even":true}));
        assert_eq!(cases[2].input, json!({"number":-3}));
        let mut inconsistent = graph_cases;
        inconsistent[0].expected_output["1"]["even"] = json!(false);
        assert!(candidate_preflight_cases(&slot, &node, &inconsistent).is_err());
    }

    #[test]
    #[ignore = "requires Docker and an exact local COMPOSER_PYTHON_IMAGE_ID"]
    fn live_candidate_preflight_rejects_zero_edge_mismatch() {
        let image = std::env::var("COMPOSER_PYTHON_IMAGE_ID").unwrap();
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "composer-edge-preflight-{}-{stamp}",
            std::process::id()
        ));
        fs::create_dir(&root).unwrap();
        let _cleanup = Scratch(root.clone());
        let slot: DiscoverySlot = serde_json::from_value(json!({
            "interface":{"description":"Classify an integer",
                "input":[{"name":"number","kind":"integer","description":"input integer"}],
                "output":[{"name":"even","kind":"boolean","description":"even parity"}]},
            "contract_cases":[{"input":{"number":4},"expected_output":{"even":true}}]
        }))
        .unwrap();
        let node = composer_integration::PolyglotGraphNode {
            component: 0,
            depends_on: vec![],
            fields: vec![],
        };
        let graph_cases = vec![
            PolyglotPipelineCase {
                input: json!({"0":{"number":0}}),
                expected_output: json!({"0":{"even":true}}),
            },
            PolyglotPipelineCase {
                input: json!({"0":{"number":-3}}),
                expected_output: json!({"0":{"even":false}}),
            },
        ];
        let expanded = candidate_preflight_cases(&slot, &node, &graph_cases).unwrap();
        assert_eq!(expanded.len(), 3);
        let fixture = |name: &str, expression: &str| {
            let source = root.join(name);
            fs::create_dir(&source).unwrap();
            fs::write(source.join("LICENSE-MIT"), "MIT License\n").unwrap();
            fs::write(source.join("main.py"), format!(
                "import json\nimport sys\ndef classify(number):\n    return {expression}\nif __name__ == '__main__':\n    request = json.load(sys.stdin)\n    print(json.dumps({{'even': classify(request['number'])}}))\n"
            )).unwrap();
            let graph = analyze_repository(&source).unwrap();
            let seed = graph.symbols.iter().find(|s| s.name == "classify").unwrap();
            let capsule = root.join(format!("{name}-capsule"));
            create_feature_capsule(
                &graph,
                &CapsuleOptions {
                    capability_id: name.into(),
                    description: "Local authored parity control".into(),
                    seed_symbol_ids: vec![seed.id.clone()],
                    output_dir: capsule.clone(),
                },
            )
            .unwrap();
            PolyglotComponent {
                capsule_root: capsule,
                language: SourceLanguage::Python,
                entrypoint: PathBuf::from("main.py"),
                runtime_image_id: image.clone(),
                contract_cases: slot.contract_cases.clone(),
            }
        };
        let mut defective = fixture("defective-parity", "number != 0 and number % 2 == 0");
        composer_integration::preflight_verified_process_component(
            &defective,
            &root.join("baseline"),
        )
        .unwrap();
        defective.contract_cases = expanded.clone();
        let rejected = composer_integration::preflight_verified_process_component(
            &defective,
            &root.join("expanded-bad"),
        );
        assert!(
            matches!(
                rejected,
                Err(composer_integration::PolyglotError::OutputMismatch { case_index: 2, .. })
            ),
            "{rejected:?}"
        );
        let mut correct = fixture("correct-parity", "number % 2 == 0");
        correct.contract_cases = expanded;
        composer_integration::preflight_verified_process_component(
            &correct,
            &root.join("expanded-good"),
        )
        .unwrap();
        assert!(!root.join("published").exists());
    }

    #[test]
    fn callable_preflight_separates_real_ast_type_evidence_from_unknowns() {
        let interface: ReviewedProcessInterface = serde_json::from_value(json!({
            "description":"Parse quantity",
            "input":[{"name":"raw","kind":"text","description":"quantity text"}],
            "output":[{"name":"quantity","kind":"integer","description":"integer quantity"}]
        }))
        .unwrap();
        let apis = composer_integration::inspect_unary_source(
            "Python",
            "quantity.py",
            "def parse_quantity(raw: str) -> int:\n    return int(raw)\n\ndef format_quantity(raw: str) -> str:\n    return raw\n\ndef unrelated(raw):\n    return raw\n",
        );
        let rows = callable_observations(&interface, "Parse quantity", &apis);
        let find = |symbol: &str| rows.iter().find(|r| r["symbol"] == symbol).unwrap();
        assert_eq!(
            find("parse_quantity")["type_evidence"],
            "declared_compatible"
        );
        assert_eq!(
            find("format_quantity")["type_evidence"],
            "contradictory_type"
        );
        assert_eq!(find("unrelated")["type_evidence"], "unknown_type");
        assert_eq!(callable_rank(&rows), 3);
        assert!(rows.iter().all(|r| r["behavior_verified"] == false));
        let js = composer_integration::inspect_unary_source(
            "JavaScript",
            "index.js",
            "module.exports = function(raw) { return true; };",
        );
        let js_rows = callable_observations(&interface, "Parse quantity", &js);
        assert_eq!(js_rows.len(), 1);
        assert_eq!(js_rows[0]["type_evidence"], "contradictory_type");
        assert_eq!(callable_rank(&js_rows), 0);
        let js = composer_integration::inspect_unary_source(
            "JavaScript",
            "index.js",
            "module.exports = function(raw) { return parseInt(raw, 10); };",
        );
        let rows = callable_observations(&interface, "Parse quantity", &js);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["type_evidence"], "unknown_type");
        assert_eq!(callable_rank(&rows), 1);
    }
    #[test]
    fn search_purposes_are_bound_to_inferred_architecture_not_slot_order() {
        let node =
            |id: &str, purpose: &str, depends_on: Vec<String>| composer_core::SubsystemPlan {
                id: id.into(),
                title: id.into(),
                purpose: purpose.into(),
                depends_on,
                risk: composer_core::DecisionRisk::High,
            };
        let plan = composer_core::compile_inferred_architecture(
            "Build a text analysis application",
            &[
                node("inferred-normalize", "Normalize Unicode labels", vec![]),
                node(
                    "inferred-count",
                    "Count tokens in normalized labels",
                    vec!["inferred-normalize".into()],
                ),
            ],
        )
        .unwrap();
        let assignments = std::collections::BTreeMap::from([
            ("inferred-normalize".to_string(), 1usize),
            ("inferred-count".to_string(), 0usize),
        ]);
        let purposes = bound_search_purposes(&plan, &assignments, 2).unwrap();
        assert_eq!(
            purposes,
            vec![
                "Count tokens in normalized labels",
                "Normalize Unicode labels"
            ]
        );
        let duplicate = std::collections::BTreeMap::from([
            ("inferred-normalize".to_string(), 0usize),
            ("inferred-count".to_string(), 0usize),
        ]);
        assert!(bound_search_purposes(&plan, &duplicate, 2).is_err());
        assert!(bound_search_purposes(&plan, &assignments, 3).is_err());
    }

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
