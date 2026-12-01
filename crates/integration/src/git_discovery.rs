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

/// Metadata-only candidates for isolated JSON process construction.
/// The entrypoint is a hypothesis, not evidence of a JSON protocol.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProcessGitCandidate {
    pub repository: String,
    pub commit: String,
    pub language: String,
    pub entrypoint: String,
    pub description: String,
    pub declared_license: String,
}
/// Advisory pinned-source observations, not proof of protocol or license.
#[derive(Debug, Clone, Serialize)]
pub struct ProcessProtocolHint {
    pub stdin_marker: bool,
    pub stdout_marker: bool,
    pub json_marker: bool,
    pub library_export_marker: bool,
    pub direct_json_process_hint: bool,
}
fn protocol_hint(language: &str, source: &str) -> ProcessProtocolHint {
    let (stdin, stdout, json, exports) = match language {
        "Python" => (
            source.contains("sys.stdin") || source.contains("input("),
            source.contains("sys.stdout") || source.contains("print("),
            source.contains("json.load") && source.contains("json.dump"),
            source.contains("def "),
        ),
        "JavaScript" => (
            source.contains("process.stdin")
                || source.contains("readFileSync(0")
                || source.contains("readFileSync( 0"),
            source.contains("process.stdout") || source.contains("console.log"),
            source.contains("JSON.parse") && source.contains("JSON.stringify"),
            source.contains("module.exports")
                || source.contains("exports.")
                || source.contains("export "),
        ),
        _ => (false, false, false, false),
    };
    ProcessProtocolHint {
        stdin_marker: stdin,
        stdout_marker: stdout,
        json_marker: json,
        library_export_marker: exports,
        direct_json_process_hint: stdin && stdout && json,
    }
}
#[cfg(test)]
mod process_protocol_tests {
    use super::*;
    #[test]
    fn process_markers_distinguish_direct_protocol_from_library() {
        let library = protocol_hint("JavaScript", "module.exports = function(x) { return x; };");
        assert!(library.library_export_marker);
        assert!(!library.direct_json_process_hint);
        let direct = protocol_hint(
            "JavaScript",
            "const x=JSON.parse(fs.readFileSync(0)); console.log(JSON.stringify(x));",
        );
        assert!(direct.direct_json_process_hint);
        let python = protocol_hint("Python", "x=json.load(sys.stdin); print(json.dumps(x))");
        assert!(python.direct_json_process_hint);
        assert!(!protocol_hint("JavaScript", "console.log('hello')").direct_json_process_hint);
    }
}
impl ProcessGitCandidate {
    pub fn inspect_protocol(&self) -> Result<ProcessProtocolHint, VerifiedRustError> {
        let repo = GitHubRepository::parse(&self.repository)
            .map_err(|e| VerifiedRustError::Unsafe(e.to_string()))?;
        if self.commit.len() != 40
            || !self.commit.bytes().all(|b| b.is_ascii_hexdigit())
            || !valid_process_entry(&self.language, &self.entrypoint)
        {
            return Err(VerifiedRustError::Unsafe(
                "invalid pinned process source".into(),
            ));
        }
        let source = gh(&[
            "api",
            "--hostname",
            "github.com",
            "-H",
            "Accept: application/vnd.github.raw+json",
            &format!(
                "repos/{}/{}/contents/{}?ref={}",
                repo.owner, repo.name, self.entrypoint, self.commit
            ),
        ])?;
        if source.len() > 128 * 1024 {
            return Err(VerifiedRustError::Unsafe(
                "process source exceeds inspection bound".into(),
            ));
        }
        Ok(protocol_hint(&self.language, &source))
    }
}
#[derive(Debug, Serialize)]
pub struct ProcessGitDiscovery {
    pub query: String,
    pub language: String,
    pub candidates: Vec<ProcessGitCandidate>,
    pub examined: usize,
    pub inspection_failures: usize,
    pub search_incomplete: bool,
}
#[derive(Deserialize)]
struct ProcessHit {
    html_url: String,
    private: bool,
    archived: bool,
    language: Option<String>,
    size: u64,
    description: Option<String>,
    license: Option<ProcessLicense>,
}
#[derive(Deserialize)]
struct ProcessLicense {
    spdx_id: String,
}
#[derive(Deserialize)]
struct ProcessPage {
    incomplete_results: bool,
    items: Vec<ProcessHit>,
}
#[derive(Deserialize)]
struct RootEntry {
    name: String,
    #[serde(rename = "type")]
    kind: String,
    size: u64,
}

fn valid_process_entry(language: &str, entry: &str) -> bool {
    if language == "Python" {
        let parts = entry.split('/').collect::<Vec<_>>();
        return (1..=2).contains(&parts.len())
            && parts
                .last()
                .and_then(|p| p.strip_suffix(".py"))
                .is_some_and(python_module_name)
            && parts[..parts.len() - 1]
                .iter()
                .all(|p| python_module_name(p));
    }
    process_entrypoints(language).is_ok_and(|names| names.contains(&entry))
}
fn python_module_name(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && s.as_bytes()[0].is_ascii_alphabetic()
        && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}
fn process_entrypoints(language: &str) -> Result<&'static [&'static str], VerifiedRustError> {
    match language {
        "Python" => Ok(&["main.py", "cli.py", "app.py"]),
        "JavaScript" => Ok(&["main.js", "index.js", "cli.js", "main.mjs", "index.mjs"]),
        _ => Err(VerifiedRustError::Unsafe(
            "unsupported process discovery language".into(),
        )),
    }
}
pub fn discover_public_process_git(
    query: &str,
    language: &str,
    limit: usize,
    excluded: &[String],
) -> Result<ProcessGitDiscovery, VerifiedRustError> {
    let names = process_entrypoints(language)?;
    if !valid_query(query) || !(1..=5).contains(&limit) {
        return Err(VerifiedRustError::Unsafe(
            "invalid process search query or limit".into(),
        ));
    }
    let search = format!(
        "{} language:{} is:public size:<=1024",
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
        "{incomplete_results,items:(.items|map({html_url,private,archived,language,size,description,license:(.license|if .==null then null else {spdx_id} end)}))}",
    ])?;
    let page: ProcessPage = serde_json::from_str(&raw)?;
    let mut candidates = vec![];
    let mut examined = 0;
    let mut failures = 0;
    let mut seen = BTreeSet::new();
    for hit in page.items.into_iter().take(10) {
        if candidates.len() >= limit {
            break;
        }
        examined += 1;
        let Ok(repo) = GitHubRepository::parse(&hit.html_url) else {
            continue;
        };
        if hit.private
            || hit.archived
            || hit.language.as_deref() != Some(language)
            || hit.size > 1024
            || excluded.iter().any(|o| o.eq_ignore_ascii_case(&repo.owner))
            || !seen.insert(repo.clone_url.to_ascii_lowercase())
        {
            continue;
        }
        let Some(license) = hit.license.map(|l| l.spdx_id).filter(|s| {
            matches!(
                s.as_str(),
                "MIT" | "Apache-2.0" | "BSD-2-Clause" | "BSD-3-Clause" | "ISC"
            )
        }) else {
            continue;
        };
        let base = format!("repos/{}/{}", repo.owner, repo.name);
        let result = (|| -> Result<Vec<ProcessGitCandidate>, VerifiedRustError> {
            let pin = gh(&[
                "api",
                "--hostname",
                "github.com",
                &format!("{base}/commits/HEAD"),
                "--jq",
                ".sha",
            ])?;
            let pin = pin.trim();
            if pin.len() != 40 || !pin.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err(VerifiedRustError::Unsafe("invalid process commit".into()));
            }
            let root = gh(&[
                "api",
                "--hostname",
                "github.com",
                &format!("{base}/contents?ref={pin}"),
                "--jq",
                "map({name,type,size})",
            ])?;
            let entries: Vec<RootEntry> = serde_json::from_str(&root)?;
            if !entries.iter().any(|e| {
                e.kind == "file"
                    && e.size > 0
                    && e.size <= 128 * 1024
                    && matches!(
                        e.name.to_ascii_lowercase().as_str(),
                        "license" | "license.md" | "license.txt" | "license-mit" | "copying"
                    )
            }) {
                return Ok(vec![]);
            }
            let description = hit
                .description
                .as_deref()
                .unwrap_or("")
                .chars()
                .filter(|c| !c.is_control())
                .take(240)
                .collect::<String>();
            Ok(names
                .iter()
                .filter(|name| {
                    entries.iter().any(|e| {
                        e.name == **name && e.kind == "file" && e.size > 0 && e.size <= 128 * 1024
                    })
                })
                .map(|name| ProcessGitCandidate {
                    repository: repo.clone_url.clone(),
                    commit: pin.into(),
                    language: language.into(),
                    entrypoint: (*name).into(),
                    description: description.clone(),
                    declared_license: license.clone(),
                })
                .collect())
        })();
        match result {
            Ok(mut found) => {
                candidates.append(&mut found);
                candidates.truncate(limit);
            }
            Err(_) => failures += 1,
        }
    }
    ensure_conclusive_empty(candidates.is_empty(), page.incomplete_results, failures, 0)?;
    Ok(ProcessGitDiscovery {
        query: query.into(),
        language: language.into(),
        candidates,
        examined,
        inspection_failures: failures,
        search_incomplete: page.incomplete_results,
    })
}

/// npm search is a source-discovery hint only. Registry metadata is untrusted;
/// the claimed Git commit, source and license must exist on public GitHub.
fn npm_metadata(path: &str) -> Result<serde_json::Value, VerifiedRustError> {
    let exe = if cfg!(windows) { "curl.exe" } else { "curl" };
    let mut cmd = Command::new(exe);
    cmd.args([
        "--disable",
        "--fail",
        "--silent",
        "--show-error",
        "--proto",
        "=https",
        "--max-time",
        "12",
        &format!("https://registry.npmjs.org/{path}"),
    ]);
    Ok(serde_json::from_str(&bounded_command(
        &mut cmd,
        "public npm metadata",
    )?)?)
}
fn npm_name(s: &str) -> bool {
    let token = |s: &str| {
        !s.is_empty()
            && s.len() <= 128
            && s.as_bytes()[0].is_ascii_alphanumeric()
            && s.bytes().all(|b| {
                b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_' | b'.')
            })
    };
    if let Some(s) = s.strip_prefix('@') {
        s.split_once('/').is_some_and(|(a, b)| token(a) && token(b))
    } else {
        token(s)
    }
}
fn npm_version(s: &str) -> bool {
    !s.is_empty() && s.len() <= 64 && semver::Version::parse(s).is_ok()
}
fn registry_repo(s: &str) -> Option<GitHubRepository> {
    let s = s.strip_prefix("git+").unwrap_or(s);
    let https;
    let s = if let Some(rest) = s.strip_prefix("git://github.com/") {
        https = format!("https://github.com/{rest}");
        &https
    } else {
        s
    };
    GitHubRepository::parse(s).ok()
}
pub fn discover_npm_process_git(
    query: &str,
    limit: usize,
    excluded: &[String],
) -> Result<Vec<ProcessGitCandidate>, VerifiedRustError> {
    if !valid_query(query) || !(1..=5).contains(&limit) {
        return Err(VerifiedRustError::Unsafe(
            "invalid npm discovery query".into(),
        ));
    }
    let search = npm_metadata(&format!(
        "-/v1/search?text={}&size=8",
        query.trim().replace(' ', "%20")
    ))?;
    let mut out = vec![];
    let Some(rows) = search["objects"].as_array() else {
        return Ok(out);
    };
    for row in rows.iter().take(8) {
        if out.len() >= limit {
            break;
        }
        let p = &row["package"];
        let (Some(name), Some(version)) = (p["name"].as_str(), p["version"].as_str()) else {
            continue;
        };
        if !npm_name(name) || !npm_version(version) || name.starts_with("@types/") {
            continue;
        }
        let Some(meta) = npm_metadata(&format!(
            "{}/{version}",
            name.replace('/', "%2F").replace('@', "%40")
        ))
        .ok() else {
            continue;
        };
        if meta["name"] != name || meta["version"] != version {
            continue;
        }
        let Some(pin) = meta["gitHead"]
            .as_str()
            .filter(|s| s.len() == 40 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        else {
            continue;
        };
        let Some(repo) = meta["repository"]["url"].as_str().and_then(registry_repo) else {
            continue;
        };
        let Some(license) = meta["license"].as_str().filter(|s| {
            matches!(
                *s,
                "MIT" | "Apache-2.0" | "BSD-2-Clause" | "BSD-3-Clause" | "ISC"
            )
        }) else {
            continue;
        };
        let entry = meta["main"]
            .as_str()
            .unwrap_or("index.js")
            .trim_start_matches("./");
        if !process_entrypoints("JavaScript")?.contains(&entry) {
            continue;
        }
        if excluded.iter().any(|o| o.eq_ignore_ascii_case(&repo.owner)) {
            continue;
        }
        let base = format!("repos/{}/{}", repo.owner, repo.name);
        let Some(info) = gh(&["api", "--hostname", "github.com", &base])
            .ok()
            .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
        else {
            continue;
        };
        if info["private"] != false || info["size"].as_u64().is_none_or(|s| s > 1024) {
            continue;
        }
        // Archived repositories may be suggested only at exact registry-published
        // revisions; the independent approval gate still owns execution.
        let Some(canonical) = info["html_url"].as_str().and_then(registry_repo) else {
            continue;
        };
        if excluded
            .iter()
            .any(|o| o.eq_ignore_ascii_case(&canonical.owner))
        {
            continue;
        }
        let Some(license_info) = gh(&[
            "api",
            "--hostname",
            "github.com",
            &format!("{base}/license?ref={pin}"),
        ])
        .ok()
        .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok()) else {
            continue;
        };
        if license_info["license"]["spdx_id"] != license {
            continue;
        }
        let description = meta["description"]
            .as_str()
            .unwrap_or("")
            .chars()
            .filter(|c| !c.is_control())
            .take(180)
            .collect::<String>();
        let candidate = ProcessGitCandidate {
            repository: canonical.clone_url,
            commit: pin.into(),
            language: "JavaScript".into(),
            entrypoint: entry.into(),
            description: format!("npm {name}@{version}: {description}"),
            declared_license: license.into(),
        };
        if candidate
            .inspect_protocol()
            .is_ok_and(|h| h.direct_json_process_hint || h.library_export_marker)
        {
            out.push(candidate);
        }
    }
    Ok(out)
}
#[cfg(test)]
mod npm_discovery_tests {
    use super::*;
    #[test]
    fn registry_inputs_are_bounded() {
        assert!(npm_name("is-even") && npm_name("@scope/package") && npm_version("1.0.0"));
        for bad in ["../x", "foo?bar", "@scope/../x", "a%2fb", "foo/bar", "--x"] {
            assert!(!npm_name(bad));
        }
        assert!(registry_repo("git+https://github.com/owner/repo.git").is_some());
        assert!(registry_repo("https://example.org/owner/repo.git").is_none());
        assert!(!npm_version("latest"));
    }
}

/// PyPI has no supported full-text JSON search. Resolve bounded inferred
/// project names and release tags; a matching tag is a hint, not proof
/// that the wheel bytes came from that Git tree.
pub fn discover_pypi_process_git(
    query: &str,
    limit: usize,
    excluded: &[String],
) -> Result<Vec<ProcessGitCandidate>, VerifiedRustError> {
    if !valid_query(query) || !(1..=5).contains(&limit) {
        return Err(VerifiedRustError::Unsafe("invalid PyPI query".into()));
    }
    let normalized = query.trim().to_ascii_lowercase().replace([' ', '_'], "-");
    let mut names = vec![normalized.clone()];
    if !normalized.starts_with("python-") {
        names.push(format!("python-{normalized}"));
    }
    let mut out = vec![];
    for name in names {
        if !npm_name(&name) || name.contains('/') {
            continue;
        }
        let exe = if cfg!(windows) { "curl.exe" } else { "curl" };
        let mut cmd = Command::new(exe);
        cmd.args([
            "--disable",
            "--fail",
            "--silent",
            "--show-error",
            "--proto",
            "=https",
            "--max-time",
            "12",
            &format!("https://pypi.org/pypi/{name}/json"),
        ]);
        let Ok(raw) = bounded_command(&mut cmd, "public PyPI metadata") else {
            continue;
        };
        let Ok(meta) = serde_json::from_str::<serde_json::Value>(&raw) else {
            continue;
        };
        let info = &meta["info"];
        let Some(version) = info["version"].as_str().filter(|v| npm_version(v)) else {
            continue;
        };
        let Some(project) = info["name"].as_str() else {
            continue;
        };
        if project.to_ascii_lowercase().replace('_', "-") != name {
            continue;
        }
        let Some(urls) = info["project_urls"].as_object() else {
            continue;
        };
        let repo = urls
            .iter()
            .filter(|(k, _)| {
                matches!(
                    k.to_ascii_lowercase().as_str(),
                    "source" | "source code" | "repository" | "homepage" | "github"
                )
            })
            .filter_map(|(_, v)| v.as_str().and_then(registry_repo))
            .next();
        let Some(repo) = repo else { continue };
        if excluded.iter().any(|o| o.eq_ignore_ascii_case(&repo.owner)) {
            continue;
        }
        let base = format!("repos/{}/{}", repo.owner, repo.name);
        let Some(repo_info) = gh(&["api", "--hostname", "github.com", &base])
            .ok()
            .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
        else {
            continue;
        };
        if repo_info["private"] != false
            || repo_info["archived"] != false
            || repo_info["size"].as_u64().is_none_or(|s| s > 1024)
        {
            continue;
        }
        let Some(pin) = [format!("v{version}"), version.to_string()]
            .iter()
            .find_map(|tag| {
                gh(&[
                    "api",
                    "--hostname",
                    "github.com",
                    &format!("{base}/commits/{tag}"),
                    "--jq",
                    ".sha",
                ])
                .ok()
                .map(|p| p.trim().to_owned())
                .filter(|p| p.len() == 40 && p.bytes().all(|b| b.is_ascii_hexdigit()))
            })
        else {
            continue;
        };
        let Some(license) = gh(&[
            "api",
            "--hostname",
            "github.com",
            &format!("{base}/license?ref={pin}"),
            "--jq",
            ".license.spdx_id",
        ])
        .ok()
        .map(|s| s.trim().to_owned())
        .filter(|s| {
            matches!(
                s.as_str(),
                "MIT" | "Apache-2.0" | "BSD-2-Clause" | "BSD-3-Clause" | "ISC"
            )
        }) else {
            continue;
        };
        let module = name.trim_start_matches("python-").replace('-', "_");
        if !python_module_name(&module) {
            continue;
        }
        let mut paths = vec![format!("{module}.py"), format!("{module}/{module}.py")];
        paths.extend(process_entrypoints("Python")?.iter().map(|s| s.to_string()));
        for entry in paths {
            let description = info["summary"]
                .as_str()
                .unwrap_or("")
                .chars()
                .filter(|c| !c.is_control())
                .take(180)
                .collect::<String>();
            let candidate = ProcessGitCandidate {
                repository: repo.clone_url.clone(),
                commit: pin.clone(),
                language: "Python".into(),
                entrypoint: entry,
                description: format!("PyPI {project}@{version} (release-tag hint): {description}"),
                declared_license: license.clone(),
            };
            if candidate
                .inspect_protocol()
                .is_ok_and(|h| h.direct_json_process_hint || h.library_export_marker)
            {
                out.push(candidate);
            }
            if out.len() >= limit {
                return Ok(out);
            }
        }
    }
    Ok(out)
}
