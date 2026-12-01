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

// Advisory read-only unary API inventory, not a license or execution approval.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PublicUnaryApi {
    pub path: String,
    pub symbol: String,
    pub input: String,
    pub output: String,
    #[serde(default)]
    pub implementation_terms: Vec<String>,
    #[serde(default)]
    pub documentation: String,
}
fn bounded_api_terms(source: &str) -> Vec<String> {
    source
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
        .filter(|v| (2..=64).contains(&v.len()))
        .map(str::to_ascii_lowercase)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .take(256)
        .collect()
}
fn api_identifier(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && s.as_bytes()[0].is_ascii_alphabetic()
        && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        && !matches!(s, "main" | "constructor" | "prototype" | "self" | "super")
}
fn python_unary_apis(path: &str, source: &str) -> Vec<PublicUnaryApi> {
    let mut parser = tree_sitter::Parser::new();
    if parser
        .set_language(&tree_sitter_python::LANGUAGE.into())
        .is_err()
    {
        return vec![];
    }
    let Some(tree) = parser.parse(source, None) else {
        return vec![];
    };
    let root = tree.root_node();
    if root.has_error() {
        return vec![];
    }
    let text = |n: tree_sitter::Node<'_>| n.utf8_text(source.as_bytes()).ok();
    let mut cursor = root.walk();
    root.named_children(&mut cursor)
        .filter_map(|node| {
            if node.kind() != "function_definition" || !text(node)?.trim_start().starts_with("def ")
            {
                return None;
            }
            let name = text(node.child_by_field_name("name")?)?;
            if !api_identifier(name) {
                return None;
            }
            let params = node.child_by_field_name("parameters")?;
            let mut children = params.walk();
            let args = params
                .named_children(&mut children)
                .filter(|n| n.kind() != "comment")
                .collect::<Vec<_>>();
            if args.len() != 1 || !matches!(args[0].kind(), "identifier" | "typed_parameter") {
                return None;
            }
            let scalar = |raw: &str| match raw.trim() {
                "str" => Some("text"),
                "int" => Some("integer"),
                "bool" => Some("boolean"),
                _ => None,
            };
            let input = if args[0].kind() == "identifier" {
                "unknown"
            } else {
                scalar(text(args[0].child_by_field_name("type")?)?)?
            };
            let output = if let Some(r) = node.child_by_field_name("return_type") {
                scalar(text(r)?)?
            } else {
                "unknown"
            };
            Some(PublicUnaryApi {
                path: path.into(),
                symbol: name.into(),
                input: input.into(),
                output: output.into(),
                implementation_terms: bounded_api_terms(text(node.child_by_field_name("body")?)?),
                documentation: String::new(),
            })
        })
        .take(16)
        .collect()
}
fn rust_unary_apis(source: &str) -> Vec<PublicUnaryApi> {
    crate::api_discovery::top_level_git_scalar_paths(source)
        .into_iter()
        .filter_map(|symbol| {
            let (docs, args, out) =
                crate::api_discovery::semantic_scalar_document(source, &symbol)?;
            let implementation = crate::api_discovery::semantic_implementation(source, &symbol)?;
            if args.len() != 1
                || !api_identifier(&symbol)
                || !matches!(args[0].as_str(), "String" | "&str" | "i64" | "bool")
                || !matches!(out.as_str(), "String" | "i64" | "bool")
            {
                return None;
            }
            Some(PublicUnaryApi {
                path: "src/lib.rs".into(),
                symbol,
                input: args[0].clone(),
                output: out,
                implementation_terms: bounded_api_terms(&implementation),
                documentation: docs.chars().filter(|c| !c.is_control()).take(240).collect(),
            })
        })
        .take(16)
        .collect()
}
/// Recheck the exact selected source bytes after acquisition, without executing them.
pub fn inspect_unary_source(language: &str, path: &str, source: &str) -> Vec<PublicUnaryApi> {
    match language {
        "Python" => python_unary_apis(path, source),
        "Rust" if path == "src/lib.rs" => rust_unary_apis(source),
        _ => vec![],
    }
}
pub fn inspect_public_unary_apis(
    candidate: &PublicComponentMetadata,
    commit: &str,
    query: &str,
) -> Result<Vec<PublicUnaryApi>, VerifiedRustError> {
    if commit.len() != 40 || !commit.bytes().all(|b| b.is_ascii_hexdigit()) || !valid_query(query) {
        return Err(VerifiedRustError::Unsafe(
            "invalid pinned API inspection request".into(),
        ));
    }
    let repo = GitHubRepository::parse(&candidate.repository)
        .map_err(|_| VerifiedRustError::Unsafe("invalid API repository".into()))?;
    let base = format!("repos/{}/{}", repo.owner, repo.name);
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
    let tree = gh(&[
        "api",
        "--hostname",
        "github.com",
        &format!("{base}/git/trees/{commit}?recursive=1"),
        "--jq",
        "{truncated:.truncated,paths:[.tree[]|select(.type==\"blob\" and .mode==\"100644\" and .size<=131072)|.path]}",
    ])?;
    let tree: serde_json::Value = serde_json::from_str(&tree)?;
    if tree["truncated"] != false {
        return Ok(vec![]);
    }
    let paths = tree["paths"]
        .as_array()
        .ok_or_else(|| VerifiedRustError::Unsafe("missing pinned API inventory".into()))?;
    let names = paths
        .iter()
        .filter_map(|v| v.as_str())
        .collect::<BTreeSet<_>>();
    if candidate.language == "Rust" {
        if !names.contains("Cargo.toml")
            || !names.contains("src/lib.rs")
            || names.contains("build.rs")
            || names.contains(".cargo/config.toml")
            || names.contains(".cargo/config")
        {
            return Ok(vec![]);
        }
        let manifest: toml::Value = raw("Cargo.toml")?
            .parse()
            .map_err(|_| VerifiedRustError::Unsafe("invalid pinned Cargo manifest".into()))?;
        let Some(root) = manifest.as_table() else {
            return Ok(vec![]);
        };
        if root
            .keys()
            .any(|k| !matches!(k.as_str(), "package" | "dependencies" | "features"))
            || manifest
                .get("package")
                .and_then(|p| p.get("edition"))
                .and_then(toml::Value::as_str)
                != Some("2021")
        {
            return Ok(vec![]);
        }
        let Some(package) = manifest.get("package").and_then(|p| p.as_table()) else {
            return Ok(vec![]);
        };
        if package.keys().any(|k| {
            !matches!(
                k.as_str(),
                "name"
                    | "version"
                    | "edition"
                    | "license"
                    | "description"
                    | "authors"
                    | "repository"
                    | "homepage"
                    | "documentation"
                    | "readme"
                    | "keywords"
                    | "categories"
                    | "publish"
                    | "rust-version"
            )
        }) {
            return Ok(vec![]);
        }
        if root
            .get("dependencies")
            .and_then(|d| d.as_table())
            .is_some_and(|deps| {
                deps.values().any(|v| {
                    !v.is_str()
                        && !v.as_table().is_some_and(|t| {
                            t.contains_key("version")
                                && t.keys().all(|k| {
                                    matches!(
                                        k.as_str(),
                                        "version" | "features" | "default-features" | "optional"
                                    )
                                })
                        })
                })
            })
        {
            return Ok(vec![]);
        }
        return Ok(rust_unary_apis(&raw("src/lib.rs")?));
    }
    if candidate.language != "Python" {
        return Ok(vec![]);
    }
    let terms = query
        .split_whitespace()
        .filter(|w| w.len() > 2)
        .map(str::to_ascii_lowercase)
        .collect::<Vec<_>>();
    let mut candidates = names
        .iter()
        .filter_map(|path| {
            let module = path.strip_suffix(".py")?;
            let parts = module.split('/').collect::<Vec<_>>();
            if parts.len() > 8
                || parts.iter().any(|p| {
                    !api_identifier(p)
                        || matches!(
                            *p,
                            "test"
                                | "tests"
                                | "examples"
                                | "docs"
                                | "setup"
                                | "conftest"
                                | "scripts"
                        )
                })
                || parts.last()?.starts_with("test_")
            {
                return None;
            }
            for i in 1..parts.len() {
                if !names.contains(format!("{}/__init__.py", parts[..i].join("/")).as_str()) {
                    return None;
                }
            }
            let lower = path.to_ascii_lowercase();
            let score = terms.iter().filter(|t| lower.contains(t.as_str())).count();
            Some((score, *path))
        })
        .collect::<Vec<_>>();
    candidates.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(b.1)));
    let mut found = Vec::new();
    for (_, path) in candidates.into_iter().take(6) {
        found.extend(python_unary_apis(path, &raw(path)?));
        if found.len() >= 16 {
            break;
        }
    }
    found.truncate(16);
    Ok(found)
}
#[cfg(test)]
mod public_unary_tests {
    use super::*;
    #[test]
    fn inventories_only_unary_callable_shapes() {
        let p = python_unary_apis(
            "pkg/tool.py",
            "def good(s: str) -> str:\n return s\n\ndef wrong(a,b):\n return a\n\nasync def later(a):\n return a\n",
        );
        assert_eq!(p.len(), 1);
        assert_eq!(p[0].symbol, "good");
        assert_eq!(p[0].input, "text");
        let r = rust_unary_apis(
            "pub fn good(s: &str)->String{s.to_owned()} pub fn wrong(x:i32)->i32{x}",
        );
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].symbol, "good");
    }
}
