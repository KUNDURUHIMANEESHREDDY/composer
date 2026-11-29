//! Offline embedding ranking. Candidate identities and permission remain Rust-owned.
//! The encoder receives only the explicit query and bounded reviewed API descriptions.
use crate::{
    UpstreamRecoveryCandidate, VerifiedRustError,
    api_signature::parse_rule,
    contract_driven::ReviewedApiInventory,
    external_discovery::{bounded_command_with_timeout, registry_source_roots},
};
use serde::Serialize;
use std::{collections::BTreeSet, fs, path::Path, process::Command};

#[derive(Debug, Serialize)]
pub struct SemanticRank {
    pub package: String,
    pub symbol: String,
    pub score: f64,
    pub embedding_score: f64,
    pub reranker_logit: Option<f64>,
    pub source_context: bool,
}

const ENCODER: &str = include_str!("semantic_encoder.py");
const NIGHTJAR: &str = include_str!("semantic_nightjar.py");

fn pinned_nightjar_requested(model: &Path) -> bool {
    model.is_absolute()
        && model.is_file()
        && model.file_name().and_then(|name| name.to_str()) == Some("model_quantized.onnx")
        && model
            .parent()
            .and_then(Path::file_name)
            .and_then(|name| name.to_str())
            == Some("onnx")
}

pub(crate) struct RankingModel<'a> {
    pub model: &'a Path,
    pub reranker: Option<&'a Path>,
    pub source_context: bool,
}

pub(crate) fn rank(
    query: &str,
    signature: Option<&str>,
    kind: &str,
    ranking: RankingModel<'_>,
    registry: &Path,
    inventory: &ReviewedApiInventory,
    excluded: &[String],
) -> Result<(Vec<UpstreamRecoveryCandidate>, Vec<SemanticRank>), VerifiedRustError> {
    let RankingModel {
        model,
        reranker,
        source_context,
    } = ranking;
    if query.trim().is_empty() || query.chars().count() > 512 || query.chars().any(char::is_control)
    {
        return Err(VerifiedRustError::Unsafe("invalid semantic query".into()));
    }
    let nightjar = pinned_nightjar_requested(model);
    if nightjar && reranker.is_some() {
        return Err(VerifiedRustError::Unsafe(
            "pinned NightJar INT8 cannot be combined with a reranker".into(),
        ));
    }
    if !nightjar
        && (!model.is_absolute() || !model.is_dir() || !model.join("model.safetensors").is_file())
    {
        return Err(VerifiedRustError::Unsafe(
            "explicit absolute local safetensors directory or pinned NightJar INT8 ONNX file required"
                .into(),
        ));
    }
    if reranker
        .is_some_and(|p| !p.is_absolute() || !p.is_dir() || !p.join("model.safetensors").is_file())
    {
        return Err(VerifiedRustError::Unsafe(
            "explicit absolute local reranker safetensors directory required".into(),
        ));
    }
    let target = signature
        .map(|sig| parse_rule(&format!("candidate={sig}")))
        .transpose()?;
    let mut candidates = Vec::new();
    let mut documents = Vec::new();
    for c in &inventory.approved_sources {
        let Ok(repo) = composer_repository::GitHubRepository::parse(&c.upstream_repository) else {
            continue;
        };
        if excluded.iter().any(|o| o.eq_ignore_ascii_case(&repo.owner)) {
            continue;
        }
        let key = format!("{}@{}", c.package, c.version_requirement);
        let Some(pin) = inventory.archive_sha256.get(&key) else {
            continue;
        };
        crate::registry_provenance::verify_archive(
            registry,
            &c.package,
            &c.version_requirement,
            pin,
        )?;
        let Some(roots) = registry_source_roots(registry, &c.package, &c.version_requirement)
        else {
            continue;
        };
        if roots.len() != 1 {
            continue;
        }
        let Some(api) =
            crate::api_discovery::semantic_public_api(&roots[0], kind, &c.public_symbol)
        else {
            continue;
        };
        // For generics and trait paths, type checking must be performed by
        // Rust, not by comparing unresolved type-variable spellings.
        if kind == "scalar"
            && !api
                .concrete_signature
                .as_ref()
                .zip(target.as_ref())
                .is_some_and(|((params, result), t)| params == &t.parameters && result == &t.result)
        {
            continue;
        }
        let mut doc = api.description;
        let mut context = api.implementation;
        // Preserve the existing root-scalar helper context when available.
        if kind == "scalar" && !c.public_symbol.contains("::") {
            let path = roots[0].join("src/lib.rs");
            let source = fs::read_to_string(path)?;
            if let Some((d, _, _)) =
                crate::api_discovery::semantic_scalar_document(&source, &c.public_symbol)
            {
                doc = d;
            }
            if source_context
                && let Some(body) =
                    crate::api_discovery::semantic_implementation(&source, &c.public_symbol)
            {
                context = body;
            }
        }
        let desc = format!(
            "{}: {}",
            c.public_symbol.replace("::", " ").replace('_', " "),
            doc
        );
        let document = if source_context || kind != "scalar" {
            // Preserve code separately from prose so model token limits cannot
            // truncate all implementation evidence behind long documentation.
            format!(
                "{}\n{}",
                desc.chars().take(200).collect::<String>(),
                context.chars().take(800).collect::<String>()
            )
        } else {
            desc.chars().take(350).collect::<String>()
        };
        documents.push(document);
        candidates.push(c.clone());
    }
    if candidates.is_empty() {
        return Ok((Vec::new(), Vec::new()));
    }
    #[derive(serde::Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Scores {
        embedding: Vec<f64>,
        reranker: Option<Vec<f64>>,
    }

    // NightJar's reviewed INT8 export is deliberately evaluated in small
    // batches. The final ordering is computed only after every candidate has
    // a score, so batching cannot silently truncate the reviewed pool.
    let batch_size = if nightjar { 8 } else { documents.len() };
    let mut scores = Scores {
        embedding: Vec::with_capacity(documents.len()),
        reranker: reranker.map(|_| Vec::with_capacity(documents.len())),
    };
    for batch in documents.chunks(batch_size) {
        let payload = serde_json::to_string(&(query, batch))?;
        if payload.encode_utf16().count() > 16000 {
            return Err(VerifiedRustError::Unsafe(
                "semantic payload too large".into(),
            ));
        }
        let mut command = Command::new("python");
        command
            .args(["-I", "-c", if nightjar { NIGHTJAR } else { ENCODER }])
            .arg(model)
            .arg(reranker.unwrap_or_else(|| Path::new("")))
            .arg(if source_context { "source" } else { "docs" })
            .arg(payload)
            .env("HF_HUB_OFFLINE", "1")
            .env("TRANSFORMERS_OFFLINE", "1")
            .env("HF_HUB_DISABLE_TELEMETRY", "1")
            .env("TOKENIZERS_PARALLELISM", "false")
            .env("OMP_NUM_THREADS", "2")
            .env("MKL_NUM_THREADS", "2");
        let raw = bounded_command_with_timeout(
            &mut command,
            "offline semantic encoder",
            std::time::Duration::from_secs(if reranker.is_some() { 180 } else { 120 }),
        )?;
        let part: Scores = serde_json::from_str(&raw)?;
        if part.embedding.len() != batch.len()
            || part
                .embedding
                .iter()
                .any(|s| !s.is_finite() || !(-1.001..=1.001).contains(s))
            || part.reranker.is_some() != reranker.is_some()
            || part.reranker.as_ref().is_some_and(|v| {
                v.len() != batch.len() || v.iter().any(|s| !s.is_finite() || s.abs() > 100.0)
            })
        {
            return Err(VerifiedRustError::Unsafe(
                "invalid encoder or reranker scores".into(),
            ));
        }
        scores.embedding.extend(part.embedding);
        if let (Some(all), Some(current)) = (scores.reranker.as_mut(), part.reranker) {
            all.extend(current);
        }
    }
    if scores.embedding.len() != candidates.len()
        || scores
            .reranker
            .as_ref()
            .is_some_and(|values| values.len() != candidates.len())
    {
        return Err(VerifiedRustError::Unsafe(
            "incomplete batched semantic scores".into(),
        ));
    }
    let mut ordered: Vec<_> = candidates
        .into_iter()
        .enumerate()
        .map(|(i, c)| {
            let embedding = scores.embedding[i];
            let logit = scores.reranker.as_ref().map(|v| v[i]);
            (c, logit.unwrap_or(embedding), embedding, logit)
        })
        .collect();
    ordered.sort_by(|a, b| {
        b.1.total_cmp(&a.1)
            .then(b.2.total_cmp(&a.2))
            .then(a.0.package.cmp(&b.0.package))
            .then(a.0.public_symbol.cmp(&b.0.public_symbol))
    });
    let report = ordered
        .iter()
        .map(|(c, s, e, l)| SemanticRank {
            package: c.package.clone(),
            symbol: c.public_symbol.clone(),
            score: *s,
            embedding_score: *e,
            reranker_logit: *l,
            source_context: source_context || kind != "scalar",
        })
        .collect();
    let mut seen = BTreeSet::new();
    let (mut primary, rest): (Vec<_>, Vec<_>) = ordered
        .into_iter()
        .partition(|(c, _, _, _)| seen.insert(c.upstream_repository.clone()));
    primary.extend(rest);
    Ok((
        primary.into_iter().take(5).map(|(c, _, _, _)| c).collect(),
        report,
    ))
}

#[cfg(test)]
mod replay_tests {
    use super::*;
    use serde::Deserialize;
    use std::{collections::BTreeMap, fs, path::PathBuf};

    #[derive(Debug, Deserialize)]
    #[serde(deny_unknown_fields)]
    struct ReplayCase {
        signature: String,
        query: String,
        expected_package: String,
        expected_symbol: String,
        domain: String,
        split: String,
    }

    #[test]
    #[ignore = "requires explicit local semantic model, reviewed inventory, registry cache and replay cases"]
    fn semantic_rank_replay_from_env() {
        let model = PathBuf::from(
            std::env::var_os("COMPOSER_SEMANTIC_EVAL_MODEL").expect("COMPOSER_SEMANTIC_EVAL_MODEL"),
        );
        let registry = PathBuf::from(
            std::env::var_os("COMPOSER_SEMANTIC_EVAL_REGISTRY")
                .expect("COMPOSER_SEMANTIC_EVAL_REGISTRY"),
        );
        let inventory_path = PathBuf::from(
            std::env::var_os("COMPOSER_SEMANTIC_EVAL_INVENTORY")
                .expect("COMPOSER_SEMANTIC_EVAL_INVENTORY"),
        );
        let cases_path = PathBuf::from(
            std::env::var_os("COMPOSER_SEMANTIC_EVAL_CASES").expect("COMPOSER_SEMANTIC_EVAL_CASES"),
        );
        let source_context =
            std::env::var("COMPOSER_SEMANTIC_EVAL_SOURCE_CONTEXT").as_deref() == Ok("1");
        let inventory: ReviewedApiInventory =
            serde_json::from_slice(&fs::read(inventory_path).unwrap()).unwrap();
        let cases: Vec<ReplayCase> =
            serde_json::from_slice(&fs::read(cases_path).unwrap()).unwrap();
        assert!(
            (1..=64).contains(&cases.len()),
            "semantic replay requires 1-64 cases"
        );

        let mut top1 = 0usize;
        let mut rows = Vec::new();
        let mut domain_counts = BTreeMap::<String, (usize, usize)>::new();
        let mut split_counts = BTreeMap::<String, (usize, usize)>::new();

        for case in cases {
            let (_, ranking) = rank(
                &case.query,
                Some(&case.signature),
                "scalar",
                RankingModel {
                    model: &model,
                    reranker: None,
                    source_context,
                },
                &registry,
                &inventory,
                &[],
            )
            .unwrap();
            assert!(!ranking.is_empty(), "empty ranking for {}", case.query);
            let expected_rank = ranking
                .iter()
                .position(|row| {
                    row.package == case.expected_package && row.symbol == case.expected_symbol
                })
                .map(|index| index + 1)
                .expect("expected reviewed candidate absent from ranking");
            let passed = expected_rank == 1;
            top1 += usize::from(passed);

            for (key, counts) in [
                (&case.domain, &mut domain_counts),
                (&case.split, &mut split_counts),
            ] {
                let entry = counts.entry(key.clone()).or_default();
                entry.0 += usize::from(passed);
                entry.1 += 1;
            }

            rows.push(serde_json::json!({
                "query": case.query,
                "expected_package": case.expected_package,
                "expected_symbol": case.expected_symbol,
                "domain": case.domain,
                "split": case.split,
                "rank": expected_rank,
                "top": {
                    "package": ranking[0].package,
                    "symbol": ranking[0].symbol,
                    "score": ranking[0].score,
                },
                "ranking": ranking,
            }));
        }

        let summarize = |counts: BTreeMap<String, (usize, usize)>| {
            counts
                .into_iter()
                .map(|(name, (passed, total))| {
                    (
                        name,
                        serde_json::json!({
                            "top1": passed,
                            "total": total,
                        }),
                    )
                })
                .collect::<BTreeMap<_, _>>()
        };
        println!(
            "SEMANTIC_REPLAY_EVIDENCE {}",
            serde_json::json!({
                "model": model,
                "source_context": source_context,
                "top1": top1,
                "total": rows.len(),
                "domains": summarize(domain_counts),
                "splits": summarize(split_counts),
                "rows": rows,
            })
        );
    }
}
