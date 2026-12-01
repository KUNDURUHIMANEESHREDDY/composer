//! Public GitHub discovery, using the upstream GitHub CLI and pinned raw source.
//! No checkout, compilation, registry publication assumption, or approval.
use crate::{VerifiedRustError, external_discovery::bounded_command};
use composer_repository::GitHubRepository;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeSet, process::Command};

const SEARCH_WINDOW: usize = 20;

#[derive(Deserialize)]
struct SearchPage {
    total_count: u64,
    incomplete_results: bool,
    items: Vec<SearchHit>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SearchHit {
    url: String,
    is_private: bool,
    is_archived: bool,
    language: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct GitDiscoveryCandidate {
    pub repository: String,
    pub commit: String,
    pub package: String,
    pub public_symbols: Vec<String>,
    pub declared_license: Option<String>,
    pub registry_name_status: &'static str,
}

#[derive(Debug, Serialize)]
pub struct GitDiscoveryReport {
    pub query: String,
    pub candidates: Vec<GitDiscoveryCandidate>,
    pub rejected: usize,
    pub search_total_count: u64,
    pub search_incomplete: bool,
    pub search_results_examined: usize,
    pub inspection_failures: usize,
    pub registry_unknown: usize,
    pub limitation: &'static str,
}

fn valid_query(q: &str) -> bool {
    !q.trim().is_empty()
        && q.len() <= 160
        && q.chars()
            .all(|c| c.is_alphanumeric() || c == ' ' || c == '_')
}

fn gh(args: &[&str]) -> Result<String, VerifiedRustError> {
    let mut cmd = Command::new("gh");
    cmd.args(args)
        .env("GH_PROMPT_DISABLED", "1")
        .env("GH_HOST", "github.com");
    bounded_command(&mut cmd, "public GitHub discovery")
}

fn sparse_index_path(package: &str) -> String {
    let name = package.to_ascii_lowercase();
    match name.len() {
        1 => format!("1/{name}"),
        2 => format!("2/{name}"),
        3 => format!("3/{}/{name}", &name[..1]),
        _ => format!("{}/{}/{name}", &name[..2], &name[2..4]),
    }
}

// A registered name is not necessarily the same upstream project. Only explicit
// 404s for the exact name and spelling variants establish name absence.
fn registry_name_status(package: &str) -> &'static str {
    let names: BTreeSet<_> = [
        package.to_ascii_lowercase(),
        package.to_ascii_lowercase().replace('_', "-"),
        package.to_ascii_lowercase().replace('-', "_"),
    ]
    .into_iter()
    .collect();
    let mut unknown = false;
    for name in names {
        let url = format!("https://index.crates.io/{}", sparse_index_path(&name));
        let mut command = Command::new(if cfg!(windows) { "curl.exe" } else { "curl" });
        command.args([
            "--disable",
            "--silent",
            "--show-error",
            "--proto",
            "=https",
            "--connect-timeout",
            "5",
            "--max-time",
            "10",
            "--output",
            if cfg!(windows) { "NUL" } else { "/dev/null" },
            "--write-out",
            "%{http_code}",
            &url,
        ]);
        match bounded_command(&mut command, "public crates.io index lookup").as_deref() {
            Ok("200") => return "registered_name",
            Ok("404") => (),
            _ => unknown = true,
        }
    }
    if unknown { "unknown" } else { "name_absent" }
}

fn inspect(repo: &GitHubRepository) -> Result<GitDiscoveryCandidate, VerifiedRustError> {
    let base = format!("repos/{}/{}", repo.owner, repo.name);
    let commit = gh(&[
        "api",
        "--hostname",
        "github.com",
        &format!("{base}/commits/HEAD"),
        "--jq",
        ".sha",
    ])?;
    let commit = commit.trim().to_owned();
    if commit.len() != 40 || !commit.bytes().all(|c| c.is_ascii_hexdigit()) {
        return Err(VerifiedRustError::Unsafe(
            "invalid GitHub commit response".into(),
        ));
    }
    let raw = |path: &str| {
        gh(&[
            "api",
            "--hostname",
            "github.com",
            "-H",
            "Accept: application/vnd.github.raw+json",
            &format!("{base}/contents/{path}?ref={commit}"),
        ])
    };
    let manifest = raw("Cargo.toml")?
        .parse::<toml::Value>()
        .map_err(|_| VerifiedRustError::Unsafe("unsupported Cargo manifest".into()))?;
    let package = manifest
        .get("package")
        .and_then(|p| p.get("name"))
        .and_then(toml::Value::as_str)
        .filter(|s| {
            !s.is_empty()
                && s.len() <= 64
                && s.bytes()
                    .all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_')
        })
        .ok_or_else(|| VerifiedRustError::Unsafe("root Cargo package required".into()))?
        .to_owned();
    if manifest
        .get("lib")
        .and_then(|v| v.get("path"))
        .and_then(toml::Value::as_str)
        .is_some_and(|v| v != "src/lib.rs")
    {
        return Err(VerifiedRustError::Unsafe(
            "custom library path not supported".into(),
        ));
    }
    let declared_license = manifest
        .get("package")
        .and_then(|p| p.get("license"))
        .and_then(toml::Value::as_str)
        .map(str::to_owned);
    let public_symbols = crate::api_discovery::top_level_git_scalar_paths(&raw("src/lib.rs")?);
    if public_symbols.is_empty() {
        return Err(VerifiedRustError::Unsafe(
            "no supported top-level scalar API".into(),
        ));
    }
    Ok(GitDiscoveryCandidate {
        repository: repo.clone_url.clone(),
        commit,
        registry_name_status: registry_name_status(&package),
        package,
        public_symbols,
        declared_license,
    })
}

pub fn discover_public_git(
    query: &str,
    limit: usize,
    excluded: &[String],
    registry_absent_only: bool,
) -> Result<GitDiscoveryReport, VerifiedRustError> {
    if !valid_query(query) || !(1..=5).contains(&limit) {
        return Err(VerifiedRustError::Unsafe(
            "plain public capability query and limit 1-5 required".into(),
        ));
    }
    let search = format!("{} language:Rust is:public", query.trim());
    let raw = gh(&[
        "api",
        "--hostname",
        "github.com",
        "--method",
        "GET",
        "search/repositories",
        "-f",
        &format!("q={search}"),
        "-f",
        &format!("per_page={SEARCH_WINDOW}"),
        "--jq",
        "{total_count, incomplete_results, items: (.items | map({url:.html_url,isPrivate:.private,isArchived:.archived,language:.language}))}",
    ])?;
    let page: SearchPage = serde_json::from_str(&raw)?;
    let mut seen = BTreeSet::new();
    let mut candidates = Vec::new();
    let mut rejected = 0;
    let mut examined = 0;
    let mut inspection_failures = 0;
    let mut registry_unknown = 0;
    for hit in page.items.into_iter().take(SEARCH_WINDOW) {
        if candidates.len() == limit {
            break;
        }
        examined += 1;
        let Ok(repo) = GitHubRepository::parse(&hit.url) else {
            rejected += 1;
            continue;
        };
        if hit.is_private
            || hit.is_archived
            || hit.language.as_deref() != Some("Rust")
            || excluded.iter().any(|o| o.eq_ignore_ascii_case(&repo.owner))
            || !seen.insert(repo.clone_url.to_ascii_lowercase())
        {
            rejected += 1;
            continue;
        }
        match inspect(&repo) {
            Ok(candidate)
                if !registry_absent_only || candidate.registry_name_status == "name_absent" =>
            {
                candidates.push(candidate)
            }
            Ok(candidate) => {
                if candidate.registry_name_status == "unknown" {
                    registry_unknown += 1;
                }
                rejected += 1;
            }
            // An explicitly missing repository or required source path is a
            // candidate rejection. Other request failures are inconclusive.
            Err(VerifiedRustError::Dependency(message)) => {
                if !message.contains("HTTP 404") {
                    inspection_failures += 1;
                }
                rejected += 1;
            }
            Err(VerifiedRustError::Unsafe(_)) => rejected += 1,
            Err(_) => {
                inspection_failures += 1;
                rejected += 1;
            }
        }
    }
    ensure_conclusive_empty(
        candidates.is_empty(),
        page.incomplete_results,
        inspection_failures,
        registry_unknown,
    )?;
    Ok(GitDiscoveryReport {
        query: query.into(),
        candidates,
        rejected,
        search_total_count: page.total_count,
        search_incomplete: page.incomplete_results,
        search_results_examined: examined,
        inspection_failures,
        registry_unknown,
        limitation: "Bounded first-page public repository search (up to 20 hits) and pinned top-level scalar API suggestions only. Search order is GitHub relevance; omitted results are not evidence of incompatibility. Registry-name absence is not proof of unpublished source identity; licenses, raw Git tree correspondence and behavior are not verified; no source is approved or executed.",
    })
}

// Empty results drive scheduler query repair. Do not turn an incomplete
// network/registry observation into an ordinary no-match result.
fn ensure_conclusive_empty(
    empty: bool,
    incomplete: bool,
    inspection_failures: usize,
    registry_unknown: usize,
) -> Result<(), VerifiedRustError> {
    if empty && (incomplete || inspection_failures > 0 || registry_unknown > 0) {
        return Err(VerifiedRustError::Dependency(format!(
            "GitHub discovery inconclusive: incomplete={incomplete}, inspection failures={inspection_failures}, unknown registry status={registry_unknown}"
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn discovery_never_treats_incomplete_empty_search_as_no_match() {
        assert!(ensure_conclusive_empty(true, false, 0, 0).is_ok());
        assert!(ensure_conclusive_empty(true, true, 0, 0).is_err());
        assert!(ensure_conclusive_empty(true, false, 1, 0).is_err());
        assert!(ensure_conclusive_empty(true, false, 0, 1).is_err());
        assert!(ensure_conclusive_empty(false, true, 1, 1).is_ok());
    }

    #[test]
    fn search_page_preserves_github_completeness_metadata() {
        let page: SearchPage = serde_json::from_str(
            r#"{"total_count":43,"incomplete_results":true,"items":[{"url":"https://github.com/example/lib","isPrivate":false,"isArchived":false,"language":"Rust"}]}"#,
        )
        .unwrap();
        assert_eq!(page.total_count, 43);
        assert!(page.incomplete_results);
        assert_eq!(page.items.len(), 1);
        assert_eq!(SEARCH_WINDOW, 20);
    }

    #[test]
    fn sparse_paths_follow_registry_layout() {
        assert_eq!(sparse_index_path("A"), "1/a");
        assert_eq!(sparse_index_path("Ab"), "2/ab");
        assert_eq!(sparse_index_path("ABC"), "3/a/abc");
        assert_eq!(sparse_index_path("Foo_Bar"), "fo/o_/foo_bar");
    }
    #[test]
    fn rejects_search_qualifiers_and_cli_options() {
        assert!(valid_query("string similarity"));
        for bad in ["", "--help", "is:private", "repo:owner/name", "a\nb"] {
            assert!(!valid_query(bad));
        }
    }
    #[test]
    fn scan_excludes_stubs_private_and_generic_apis() {
        let text = "pub fn score(a: u32) -> u32 { a } fn hidden() {} pub fn stub() { todo!() } pub fn generic<T>(a:T)->T {a}";
        assert_eq!(
            crate::api_discovery::top_level_git_scalar_paths(text),
            ["score"]
        );
    }
}

// Public multi-language metadata discovery. Selection remains advisory:
// a repository's description and declared license do not establish usable APIs.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PublicComponentMetadata {
    pub repository: String,
    pub language: String,
    pub description: String,
    pub declared_license: String,
}

pub fn search_public_component_metadata(
    query: &str,
    language: &str,
) -> Result<Vec<PublicComponentMetadata>, VerifiedRustError> {
    if !valid_query(query)
        || !matches!(
            language,
            "Rust" | "Python" | "TypeScript" | "Go" | "C" | "C++"
        )
    {
        return Err(VerifiedRustError::Unsafe("invalid component search".into()));
    }
    let search = format!(
        "{} language:\"{}\" is:public archived:false",
        query.trim(),
        language
    );
    let raw = gh(&[
        "api",
        "--hostname",
        "github.com",
        "--method",
        "GET",
        "search/repositories",
        "-f",
        &format!("q={search}"),
        "-f",
        "per_page=10",
        "--jq",
        "{incomplete:.incomplete_results,items:[.items[]|{repository:.html_url,language:.language,description:(.description//\"\"),declared_license:(.license.spdx_id//\"\"),private:.private,archived:.archived}]}",
    ])?;
    let page: serde_json::Value = serde_json::from_str(&raw)?;
    if page["incomplete"] != false {
        return Err(VerifiedRustError::Dependency(
            "incomplete public component search".into(),
        ));
    }
    let mut result = Vec::new();
    let mut seen = BTreeSet::new();
    for row in page["items"]
        .as_array()
        .ok_or_else(|| VerifiedRustError::Unsafe("invalid component search page".into()))?
        .iter()
        .take(10)
    {
        if row["private"] != false || row["archived"] != false || row["language"] != language {
            continue;
        }
        let Ok(mut candidate) = serde_json::from_value::<PublicComponentMetadata>(row.clone())
        else {
            continue;
        };
        let Ok(repo) = GitHubRepository::parse(&candidate.repository) else {
            continue;
        };
        if candidate.declared_license.is_empty()
            || candidate.declared_license == "NOASSERTION"
            || candidate.declared_license.len() > 80
            || !seen.insert(repo.clone_url.to_ascii_lowercase())
        {
            continue;
        }
        candidate.repository = repo.clone_url;
        candidate.description = candidate
            .description
            .chars()
            .filter(|c| !c.is_control())
            .take(240)
            .collect();
        result.push(candidate);
        if result.len() == 5 {
            break;
        }
    }
    Ok(result)
}

pub fn pin_public_component_metadata(
    candidate: &PublicComponentMetadata,
) -> Result<String, VerifiedRustError> {
    let repo = GitHubRepository::parse(&candidate.repository)
        .map_err(|_| VerifiedRustError::Unsafe("invalid selected repository".into()))?;
    let base = format!("repos/{}/{}", repo.owner, repo.name);
    let raw = gh(&[
        "api",
        "--hostname",
        "github.com",
        &base,
        "--jq",
        "{private:.private,archived:.archived,language:.language,license:.license.spdx_id}",
    ])?;
    let metadata: serde_json::Value = serde_json::from_str(&raw)?;
    if metadata["private"] != false
        || metadata["archived"] != false
        || metadata["language"] != candidate.language
        || metadata["license"] != candidate.declared_license
    {
        return Err(VerifiedRustError::Unsafe(
            "selected repository identity changed".into(),
        ));
    }
    let commit = gh(&[
        "api",
        "--hostname",
        "github.com",
        &format!("{base}/commits/HEAD"),
        "--jq",
        ".sha",
    ])?;
    let commit = commit.trim();
    if commit.len() != 40 || !commit.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(VerifiedRustError::Unsafe("invalid selected commit".into()));
    }
    Ok(commit.to_ascii_lowercase())
}
