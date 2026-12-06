use composer_intelligence::{analyze_repository, recommend_feature_seeds};
use std::{fs, path::PathBuf};

const REQUIREMENT: &str = "Extract the actual graph execution runtime: compile directed state graphs, schedule independent tasks, propagate state, route conditional edges, checkpoint progress and resume after interruption. Exclude UI, CLI, cloud hosting and examples.";

#[test]
fn explicit_exclusion_does_not_promote_examples() {
    let root = std::env::temp_dir().join(format!("composer-ranking-{}", uuid::Uuid::new_v4()));
    for (file, content) in [
        (
            "libs/cli/examples/graph.py",
            "def workflow_state_graph(): pass\n",
        ),
        ("libs/runtime/graph/state.py", "class StateGraph: pass\n"),
        (
            "libs/runtime/graph/executor.py",
            "def execute_graph(): pass\n",
        ),
    ] {
        let path = root.join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }
    let graph = analyze_repository(&root).unwrap();
    let hits = recommend_feature_seeds(&graph, "durable-workflow-core", REQUIREMENT, 12);
    fs::remove_dir_all(root).unwrap();
    assert!(!hits.is_empty());
    assert!(
        hits.iter().all(|h| h.file_path.starts_with("libs/runtime")),
        "excluded candidates: {hits:?}"
    );
}

#[test]
#[ignore = "requires the pinned upstream checkout in COMPOSER_LANGGRAPH_SOURCE"]
fn pinned_langgraph_runtime_selection() {
    let root = PathBuf::from(std::env::var_os("COMPOSER_LANGGRAPH_SOURCE").unwrap());
    let graph = analyze_repository(&root).unwrap();
    let hits = recommend_feature_seeds(&graph, "durable-workflow-core", REQUIREMENT, 12);
    for hit in &hits {
        println!("{} {} {}", hit.score, hit.name, hit.file_path.display());
    }
    assert_eq!(hits.len(), 12);
    assert!(
        hits.iter()
            .all(|h| !h.file_path.starts_with("libs/cli/examples")),
        "CLI example ranked despite exclusion"
    );
    assert!(
        hits.iter().any(
            |h| h.file_path.starts_with("libs/langgraph/langgraph/pregel")
                || h.file_path == PathBuf::from("libs/langgraph/langgraph/graph/state.py")
        ),
        "no core graph execution source in recommendations"
    );
}

// Diagnostic artifact only. No upstream code is executed or approved.
#[test]
#[ignore = "requires pinned upstream source and an unused COMPOSER_LANGGRAPH_CAPSULE path"]
fn pinned_langgraph_capsule_diagnostic() {
    use composer_intelligence::{CapsuleOptions, create_feature_capsule};
    use std::process::Command;
    let root = PathBuf::from(std::env::var_os("COMPOSER_LANGGRAPH_SOURCE").unwrap());
    let destination = PathBuf::from(std::env::var_os("COMPOSER_LANGGRAPH_CAPSULE").unwrap());
    let revision = Command::new("git")
        .arg("-C")
        .arg(&root)
        .args(["rev-parse", "HEAD"])
        .output()
        .unwrap();
    assert!(revision.status.success());
    assert_eq!(
        String::from_utf8(revision.stdout).unwrap().trim(),
        "1947e3b58703d9a1f62db6a29af3376c44ad0c25"
    );
    let graph = analyze_repository(&root).unwrap();
    let hits = recommend_feature_seeds(&graph, "durable-workflow-core", REQUIREMENT, 12);
    let capsule = create_feature_capsule(
        &graph,
        &CapsuleOptions {
            capability_id: "durable-workflow-core".to_owned(),
            description: REQUIREMENT.to_owned(),
            seed_symbol_ids: hits.iter().map(|hit| hit.symbol_id.clone()).collect(),
            output_dir: destination.clone(),
        },
    )
    .unwrap();
    let manifest = capsule.manifest;
    assert_eq!(
        manifest.source_commit_sha.as_deref(),
        Some("1947e3b58703d9a1f62db6a29af3376c44ad0c25")
    );
    println!(
        "DIAGNOSTIC_SOURCE_FILES={} UNRESOLVED_IMPORTS={} UNFOLLOWED_REFERENCES={}",
        manifest.included_source_files.len(),
        manifest.external_or_unresolved_imports.len(),
        manifest.unfollowed_symbol_references.len()
    );
    for path in &manifest.included_source_files {
        println!("SOURCE {}", path.display());
    }
    println!("CAPSULE {}", destination.display());
    // The diagnostic deliberately keeps the partial capsule for independent
    // inspection; this is not a runnable application or dependency closure pass.
}
