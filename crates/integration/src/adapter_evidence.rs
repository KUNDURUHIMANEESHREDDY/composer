//! Artifact-backed evidence for the existing isolated JSON process route.
//! A review is an explicit external assertion, never inferred from file presence.
use crate::{
    AdapterCandidate, AdapterEvidence, AdapterKind, AdapterLanguage, PolyglotContractCase,
    verify_capsule,
};
use composer_intelligence::SourceLanguage;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
    process::Command,
};

const MAX_CONTRACT_BYTES: usize = 1024 * 1024;

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProcessAdapterReview {
    pub manifest_sha256: String,
    pub repository_url: String,
    pub commit_sha: String,
    pub entrypoint: PathBuf,
    pub contracts_sha256: String,
    pub runtime_image_id: String,
    pub source: AdapterLanguage,
    pub target: AdapterLanguage,
    pub license_reviewed: bool,
    pub dependency_closure_reviewed: bool,
    pub interface_reviewed: bool,
    pub independent_contract_reviewed: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct ProcessAdapterObservation {
    pub manifest_sha256: String,
    pub contracts_sha256: String,
    pub verified_files: usize,
    pub contract_cases: usize,
    pub review_matches_artifacts: bool,
    pub runtime_present: bool,
    /// The capsule hash check does not establish upstream authenticity.
    pub upstream_authenticity_attested: bool,
    pub blockers: Vec<&'static str>,
}

fn hex(s: &str, n: usize) -> bool {
    s.len() == n
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
fn language_matches(lang: AdapterLanguage, p: &Path) -> bool {
    matches!(
        (lang, SourceLanguage::from_path(p)),
        (AdapterLanguage::Rust, Some(SourceLanguage::Rust))
            | (AdapterLanguage::Python, Some(SourceLanguage::Python))
            | (
                AdapterLanguage::JavaScript,
                Some(SourceLanguage::JavaScript)
            )
            | (
                AdapterLanguage::TypeScript,
                Some(SourceLanguage::TypeScript)
            )
            | (AdapterLanguage::Go, Some(SourceLanguage::Go))
            | (AdapterLanguage::C, Some(SourceLanguage::C))
            | (AdapterLanguage::Cpp, Some(SourceLanguage::Cpp))
    )
}
fn valid_entrypoint(
    r: &ProcessAdapterReview,
    manifest: &composer_intelligence::CapsuleManifest,
) -> bool {
    // Only file-backed, reviewed process entrypoints in this first slice.
    if r.source == AdapterLanguage::Rust {
        return r.entrypoint == Path::new("Cargo.toml")
            && manifest.files.iter().any(|f| {
                f.file_kind == "dependency_manifest"
                    && f.source_path.as_deref() == Some(r.entrypoint.as_path())
            })
            && manifest
                .included_source_files
                .iter()
                .any(|p| language_matches(r.source, p));
    }
    let extension = r
        .entrypoint
        .extension()
        .and_then(|x| x.to_str())
        .unwrap_or("");
    if !matches!(
        (r.source, extension),
        (AdapterLanguage::Python, "py")
            | (AdapterLanguage::JavaScript, "js" | "mjs" | "cjs")
            | (AdapterLanguage::TypeScript, "ts" | "mts" | "cts")
            | (AdapterLanguage::Go, "go")
            | (AdapterLanguage::C, "c")
            | (AdapterLanguage::Cpp, "cpp" | "cc" | "cxx")
    ) {
        return false;
    }
    manifest.files.iter().any(|f| {
        f.file_kind == "source" && f.source_path.as_deref() == Some(r.entrypoint.as_path())
    })
}
fn read_contracts(path: &Path) -> Result<(String, Vec<PolyglotContractCase>), String> {
    let m = fs::symlink_metadata(path).map_err(|e| e.to_string())?;
    if !m.file_type().is_file() || m.len() > MAX_CONTRACT_BYTES as u64 {
        return Err("contract must be a bounded regular file".into());
    }
    let mut bytes = Vec::new();
    fs::File::open(path)
        .map_err(|e| e.to_string())?
        .take((MAX_CONTRACT_BYTES + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() > MAX_CONTRACT_BYTES {
        return Err("contract file exceeds limit".into());
    }
    let cases: Vec<PolyglotContractCase> =
        serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    if !(1..=32).contains(&cases.len()) {
        return Err("expected one to 32 independent contract cases".into());
    }
    for (i, case) in cases.iter().enumerate() {
        if cases[..i]
            .iter()
            .any(|prior| prior.input == case.input && prior.expected_output != case.expected_output)
        {
            return Err("contradictory contract cases for identical input".into());
        }
    }
    Ok((format!("{:x}", Sha256::digest(&bytes)), cases))
}

/// Read-only Docker inspection. Does not pull images, start a runtime or execute capsule code.
pub fn observe_process_adapter(
    capsule: &Path,
    contracts: &Path,
    review: &ProcessAdapterReview,
) -> Result<(AdapterCandidate, ProcessAdapterObservation), String> {
    observe(capsule, contracts, review, |id| {
        Command::new("docker")
            .args(["image", "inspect", "--format", "{{.Id}}", id])
            .output()
            .ok()
            .is_some_and(|out| {
                out.status.success()
                    && std::str::from_utf8(&out.stdout)
                        .ok()
                        .is_some_and(|s| s.trim() == id)
            })
    })
}
fn observe(
    capsule: &Path,
    contracts: &Path,
    r: &ProcessAdapterReview,
    inspect: impl FnOnce(&str) -> bool,
) -> Result<(AdapterCandidate, ProcessAdapterObservation), String> {
    let verified = verify_capsule(capsule).map_err(|e| e.to_string())?;
    let (contracts_sha256, cases) = read_contracts(contracts)?;
    let manifest = &verified.manifest;
    let verification = &verified.verification;
    let source_matches = hex(&r.commit_sha, 40)
        && manifest.source_commit_sha.as_deref() == Some(r.commit_sha.as_str())
        && !r.repository_url.is_empty()
        && manifest.source_repository_url.as_deref() == Some(r.repository_url.as_str());
    let entry_matches = valid_entrypoint(r, manifest);
    let review_matches = hex(&r.manifest_sha256, 64)
        && r.manifest_sha256 == verification.manifest_sha256
        && r.contracts_sha256 == contracts_sha256
        && source_matches
        && entry_matches;
    let valid_id = r
        .runtime_image_id
        .strip_prefix("sha256:")
        .is_some_and(|s| hex(s, 64));
    let runtime_present = valid_id && inspect(&r.runtime_image_id);
    let mut blockers = vec![];
    if !source_matches {
        blockers.push("source_pin_mismatch");
    }
    if !entry_matches {
        blockers.push("entrypoint_not_in_verified_capsule");
    }
    if !review_matches {
        blockers.push("review_does_not_match_artifacts");
    }
    if !runtime_present {
        blockers.push("immutable_runtime_not_present");
    }
    if verification.license_evidence_files == 0 {
        blockers.push("license_artifact_missing");
    }
    let candidate = AdapterCandidate {
        kind: AdapterKind::ProcessBridge,
        source: r.source,
        target: r.target,
        evidence: AdapterEvidence {
            pinned_source: review_matches,
            reviewed_license: review_matches
                && r.license_reviewed
                && verification.license_evidence_files > 0,
            reviewed_dependencies: review_matches && r.dependency_closure_reviewed,
            independent_contract: review_matches && r.independent_contract_reviewed,
            reviewed_interface: review_matches && r.interface_reviewed,
            pinned_runtime: runtime_present,
        },
    };
    Ok((
        candidate,
        ProcessAdapterObservation {
            manifest_sha256: verification.manifest_sha256.clone(),
            contracts_sha256,
            verified_files: verification.verified_files,
            contract_cases: cases.len(),
            review_matches_artifacts: review_matches,
            runtime_present,
            upstream_authenticity_attested: verification.authenticity_attested,
            blockers,
        },
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{AdapterPolicy, select_adapter};
    use composer_intelligence::{CapsuleOptions, analyze_repository, create_feature_capsule};
    struct Fixture {
        root: PathBuf,
        capsule: PathBuf,
        contracts: PathBuf,
        review: ProcessAdapterReview,
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }
    fn fixture() -> Fixture {
        let root = std::env::temp_dir().join(format!(
            "composer-adapter-evidence-{}",
            uuid::Uuid::new_v4()
        ));
        let source = root.join("source");
        fs::create_dir_all(&source).unwrap();
        fs::write(source.join("main.py"), "def double(x):\n    return x*2\n").unwrap();
        fs::write(source.join("LICENSE"), "MIT fixture\n").unwrap();
        let graph = analyze_repository(&source).unwrap();
        let seed = graph.symbols.iter().find(|s| s.name == "double").unwrap();
        let capsule = root.join("capsule");
        create_feature_capsule(
            &graph,
            &CapsuleOptions {
                capability_id: "double".into(),
                description: "double".into(),
                seed_symbol_ids: vec![seed.id.clone()],
                output_dir: capsule.clone(),
            },
        )
        .unwrap();
        // Synthetic pinned provenance is test data, not upstream attestation.
        let mp = capsule.join("manifest.json");
        let mut manifest: serde_json::Value =
            serde_json::from_slice(&fs::read(&mp).unwrap()).unwrap();
        let commit = "a".repeat(40);
        let url = "https://github.com/example/fixture".to_string();
        manifest["source_commit_sha"] = serde_json::json!(commit);
        manifest["source_repository_url"] = serde_json::json!(url);
        fs::write(&mp, serde_json::to_vec(&manifest).unwrap()).unwrap();
        let contracts = root.join("contracts.json");
        fs::write(&contracts, br#"[{"input":2,"expected_output":4}]"#).unwrap();
        let review = ProcessAdapterReview {
            manifest_sha256: verify_capsule(&capsule)
                .unwrap()
                .verification
                .manifest_sha256,
            repository_url: url,
            commit_sha: commit,
            entrypoint: "main.py".into(),
            contracts_sha256: read_contracts(&contracts).unwrap().0,
            runtime_image_id: format!("sha256:{}", "b".repeat(64)),
            source: AdapterLanguage::Python,
            target: AdapterLanguage::JavaScript,
            license_reviewed: true,
            dependency_closure_reviewed: true,
            interface_reviewed: true,
            independent_contract_reviewed: true,
        };
        Fixture {
            root,
            capsule,
            contracts,
            review,
        }
    }
    fn selected(c: AdapterCandidate) -> Option<AdapterKind> {
        select_adapter(&[c], AdapterPolicy::default())
            .unwrap()
            .selected
    }
    #[test]
    fn exact_review_is_matched_but_never_attests_upstream() {
        let f = fixture();
        let (c, o) = observe(&f.capsule, &f.contracts, &f.review, |_| true).unwrap();
        assert_eq!(selected(c), Some(AdapterKind::ProcessBridge));
        assert!(o.review_matches_artifacts && o.runtime_present);
        assert!(!o.upstream_authenticity_attested);
    }
    #[test]
    fn modified_contract_or_review_blocks_selection() {
        let mut f = fixture();
        fs::write(&f.contracts, br#"[{"input":3,"expected_output":6}]"#).unwrap();
        let (c, o) = observe(&f.capsule, &f.contracts, &f.review, |_| true).unwrap();
        assert_eq!(selected(c), None);
        assert!(!o.review_matches_artifacts);
        f.review.contracts_sha256 = read_contracts(&f.contracts).unwrap().0;
        f.review.license_reviewed = false;
        assert_eq!(
            selected(
                observe(&f.capsule, &f.contracts, &f.review, |_| true)
                    .unwrap()
                    .0
            ),
            None
        );
    }
    #[test]
    fn tampered_capsule_is_rejected_before_runtime_probe() {
        let f = fixture();
        fs::write(f.capsule.join("source/main.py"), "changed\n").unwrap();
        assert!(
            observe(&f.capsule, &f.contracts, &f.review, |_| panic!(
                "runtime probe not allowed"
            ))
            .is_err()
        );
    }
    #[test]
    fn missing_runtime_and_incorrect_entrypoint_fail_closed() {
        let mut f = fixture();
        assert_eq!(
            selected(
                observe(&f.capsule, &f.contracts, &f.review, |_| false)
                    .unwrap()
                    .0
            ),
            None
        );
        f.review.entrypoint = "missing.py".into();
        assert_eq!(
            selected(
                observe(&f.capsule, &f.contracts, &f.review, |_| true)
                    .unwrap()
                    .0
            ),
            None
        );
        f.review.runtime_image_id = "python:latest".into();
        assert_eq!(
            selected(
                observe(&f.capsule, &f.contracts, &f.review, |_| panic!(
                    "mutable runtime"
                ))
                .unwrap()
                .0
            ),
            None
        );
    }
    #[test]
    fn contradictory_cases_rejected() {
        let f = fixture();
        fs::write(
            &f.contracts,
            br#"[{"input":2,"expected_output":4},{"input":2,"expected_output":5}]"#,
        )
        .unwrap();
        assert!(
            observe(&f.capsule, &f.contracts, &f.review, |_| panic!(
                "invalid contract"
            ))
            .is_err()
        );
    }
}
