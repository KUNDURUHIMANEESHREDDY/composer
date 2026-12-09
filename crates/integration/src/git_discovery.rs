//! Public GitHub discovery, using the upstream GitHub CLI and pinned raw source.
//! No checkout, compilation, registry publication assumption, or approval.
use crate::{VerifiedRustError, external_discovery::bounded_command};
use composer_repository::GitHubRepository;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeSet, process::Command};

const SEARCH_WINDOW: usize = 20;

// Only the explicitly read-only discovery entry point opens this scope.
// No persistent, process-wide, or cross-thread cache; transport failures
// are never memoized. The raw response is revalidated by each caller.
const METADATA_CACHE_ENTRIES: usize = 256;
const METADATA_CACHE_BYTES: usize = 8 * 1024 * 1024;
#[derive(Debug, Clone)]
enum CachedMetadata {
    Present(String),
    NotFound,
}
#[derive(Debug, Default, Serialize)]
pub struct PublicDiscoveryCacheStats {
    pub hits: usize,
    pub misses: usize,
    pub stored: usize,
    pub bytes: usize,
    pub not_found_hits: usize,
}
#[derive(Default)]
struct PublicDiscoveryCache {
    values: std::collections::BTreeMap<Vec<String>, CachedMetadata>,
    stats: PublicDiscoveryCacheStats,
}
thread_local! {
    static PUBLIC_DISCOVERY_CACHE: std::cell::RefCell<Option<PublicDiscoveryCache>> = const { std::cell::RefCell::new(None) };
}
struct CacheScope(Option<PublicDiscoveryCache>);
impl Drop for CacheScope {
    fn drop(&mut self) {
        PUBLIC_DISCOVERY_CACHE.with(|c| c.replace(self.0.take()));
    }
}
pub fn with_public_discovery_cache<T>(
    operation: impl FnOnce() -> T,
) -> (T, PublicDiscoveryCacheStats) {
    let prior = PUBLIC_DISCOVERY_CACHE.with(|c| c.replace(Some(PublicDiscoveryCache::default())));
    let _scope = CacheScope(prior);
    let result = operation();
    let stats = PUBLIC_DISCOVERY_CACHE.with(|c| {
        let mut cache = c.borrow_mut();
        std::mem::take(&mut cache.as_mut().expect("active discovery scope").stats)
    });
    (result, stats)
}
fn cached_metadata(
    key: Vec<String>,
    fetch: impl FnOnce() -> Result<CachedMetadata, VerifiedRustError>,
) -> Result<CachedMetadata, VerifiedRustError> {
    let hit = PUBLIC_DISCOVERY_CACHE.with(|cell| {
        let mut cache = cell.borrow_mut();
        let cache = cache.as_mut()?;
        if let Some(value) = cache.values.get(&key) {
            cache.stats.hits += 1;
            cache.stats.not_found_hits += usize::from(matches!(value, CachedMetadata::NotFound));
            Some(value.clone())
        } else {
            cache.stats.misses += 1;
            None
        }
    });
    if let Some(value) = hit {
        return Ok(value);
    }
    let result = fetch()?;
    PUBLIC_DISCOVERY_CACHE.with(|cell| {
        if let Some(cache) = cell.borrow_mut().as_mut() {
            let bytes = key.iter().map(String::len).sum::<usize>()
                + match &result {
                    CachedMetadata::Present(s) => s.len(),
                    CachedMetadata::NotFound => 0,
                };
            if cache.values.len() < METADATA_CACHE_ENTRIES
                && bytes <= METADATA_CACHE_BYTES.saturating_sub(cache.stats.bytes)
                && !cache.values.contains_key(&key)
            {
                cache.values.insert(key, result.clone());
                cache.stats.stored += 1;
                cache.stats.bytes += bytes;
            }
        }
    });
    Ok(result)
}
// Restrict memoization to exact repo GET requests in the forms generated
// by this module; never cache search pages, mutations, or arbitrary flags.
fn repository_get(args: &[&str]) -> bool {
    let valid_path = |p: &str| p.starts_with("repos/") && !p.contains(['\r', '\n']);
    match args {
        ["api", "--hostname", "github.com", path] => valid_path(path),
        ["api", "--hostname", "github.com", path, "--jq", _] => valid_path(path),
        [
            "api",
            "--hostname",
            "github.com",
            "-H",
            "Accept: application/vnd.github.raw+json",
            path,
        ] => valid_path(path),
        _ => false,
    }
}

fn pypi_metadata(name: &str) -> Result<CachedMetadata, VerifiedRustError> {
    cached_metadata(vec!["pypi".into(), name.into()], || {
        let exe = if cfg!(windows) { "curl.exe" } else { "curl" };
        let mut cmd = Command::new(exe);
        // No --fail: parse exact HTTP status rather than treating 404
        // as a transport outage. Do not cache other statuses or bad JSON.
        cmd.args([
            "--disable",
            "--silent",
            "--show-error",
            "--proto",
            "=https",
            "--max-time",
            "12",
            "--write-out",
            "\n%{http_code}",
            &format!("https://pypi.org/pypi/{name}/json"),
        ]);
        let output = bounded_command(&mut cmd, "public PyPI metadata")?;
        parse_pypi_response(&output)
    })
}
fn parse_pypi_response(output: &str) -> Result<CachedMetadata, VerifiedRustError> {
    let (body, status) = output
        .trim_end()
        .rsplit_once('\n')
        .ok_or_else(|| VerifiedRustError::Dependency("PyPI HTTP status absent".into()))?;
    match status {
        "404" => Ok(CachedMetadata::NotFound),
        "200" => {
            let value: serde_json::Value = serde_json::from_str(body)?;
            if !value.is_object() {
                return Err(VerifiedRustError::Unsafe(
                    "invalid PyPI metadata object".into(),
                ));
            }
            Ok(CachedMetadata::Present(body.into()))
        }
        _ => Err(VerifiedRustError::Dependency(
            "PyPI metadata HTTP failure".into(),
        )),
    }
}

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
    if !repository_get(args) {
        return bounded_command(&mut cmd, "public GitHub discovery");
    }
    let key = std::iter::once("github".to_owned())
        .chain(args.iter().map(|s| s.to_string()))
        .collect();
    match cached_metadata(key, || {
        bounded_command(&mut cmd, "public GitHub discovery").map(CachedMetadata::Present)
    })? {
        CachedMetadata::Present(raw) => Ok(raw),
        CachedMetadata::NotFound => Err(VerifiedRustError::Dependency(
            "unexpected GitHub cache status".into(),
        )),
    }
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
    fn discovery_metadata_cache_is_scoped_and_does_not_retain_failures() {
        use std::cell::Cell;
        let calls = Cell::new(0);
        let key = || vec!["github".into(), "fixture".into()];
        let lookup = || {
            cached_metadata(key(), || {
                calls.set(calls.get() + 1);
                Ok(CachedMetadata::Present("fixture".into()))
            })
        };
        let (_, stats) = with_public_discovery_cache(|| {
            assert!(matches!(lookup().unwrap(), CachedMetadata::Present(_)));
            assert!(matches!(lookup().unwrap(), CachedMetadata::Present(_)));
            let (_, nested) = with_public_discovery_cache(|| {
                lookup().unwrap();
            });
            assert_eq!(nested.hits, 0);
            lookup().unwrap();
            for _ in 0..2 {
                assert!(
                    cached_metadata(vec!["failure".into()], || {
                        calls.set(calls.get() + 1);
                        Err(VerifiedRustError::Dependency("temporary failure".into()))
                    })
                    .is_err()
                );
            }
            for _ in 0..2 {
                assert!(matches!(
                    cached_metadata(vec!["missing".into()], || {
                        calls.set(calls.get() + 1);
                        Ok(CachedMetadata::NotFound)
                    })
                    .unwrap(),
                    CachedMetadata::NotFound
                ));
            }
        });
        assert_eq!(stats.hits, 3);
        assert_eq!(stats.not_found_hits, 1);
        assert_eq!(stats.stored, 2);
        assert_eq!(stats.misses, 4);
        assert_eq!(calls.get(), 5);
        lookup().unwrap();
        lookup().unwrap();
        assert_eq!(calls.get(), 7);
    }

    #[test]
    fn discovery_metadata_cache_bounds_and_http_classification() {
        assert!(repository_get(&[
            "api",
            "--hostname",
            "github.com",
            "repos/a/b/commits/HEAD",
            "--jq",
            ".sha"
        ]));
        assert!(!repository_get(&[
            "api",
            "--hostname",
            "github.com",
            "search/repositories"
        ]));
        assert!(!repository_get(&[
            "api",
            "--hostname",
            "github.com",
            "repos/a/b",
            "--method",
            "DELETE"
        ]));
        assert!(matches!(
            parse_pypi_response("{}\n404").unwrap(),
            CachedMetadata::NotFound
        ));
        assert!(matches!(
            parse_pypi_response("{}\n200").unwrap(),
            CachedMetadata::Present(_)
        ));
        for value in ["{}\n429", "{}\n503", "oops\n200", "no status", "[]\n200"] {
            assert!(parse_pypi_response(value).is_err(), "{value}");
        }
        let (_, stats) = with_public_discovery_cache(|| {
            for i in 0..METADATA_CACHE_ENTRIES + 3 {
                cached_metadata(vec![i.to_string()], || Ok(CachedMetadata::NotFound)).unwrap();
            }
        });
        assert_eq!(stats.stored, METADATA_CACHE_ENTRIES);
        let (_, stats) = with_public_discovery_cache(|| {
            cached_metadata(vec!["oversize".into()], || {
                Ok(CachedMetadata::Present("x".repeat(METADATA_CACHE_BYTES)))
            })
            .unwrap();
        });
        assert_eq!(stats.stored, 0);
    }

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
    pub unary_apis: Vec<PublicUnaryApi>,
    pub multi_argument_declarations: Vec<composer_intelligence::MultiArgumentCallable>,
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
        unary_apis: vec![],
        multi_argument_declarations: vec![],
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
        let mut hint = protocol_hint(&self.language, &source);
        if hint.library_export_marker && !hint.direct_json_process_hint {
            hint.unary_apis = inspect_unary_source(&self.language, &self.entrypoint, &source);
            let language = if self.language == "Python" {
                composer_intelligence::SourceLanguage::Python
            } else {
                composer_intelligence::SourceLanguage::JavaScript
            };
            hint.multi_argument_declarations =
                composer_intelligence::inspect_multi_argument_callables(language, &source);
        }
        Ok(hint)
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
        return valid_python_entry(entry);
    }
    process_entrypoints(language).is_ok_and(|names| names.contains(&entry))
        || (language == "JavaScript" && entry.contains('/') && valid_javascript_entry(entry))
}

// Only ordinary source paths supported by the repository inventory and scalar
// bridge. Generated trees, non-runtime code and Windows device names stay out.
pub fn valid_javascript_entry(entry: &str) -> bool {
    let Some(stem) = entry.strip_suffix(".js") else {
        return false;
    };
    let parts = stem.split('/').collect::<Vec<_>>();
    if !(1..=5).contains(&parts.len()) || (parts.len() > 1 && !matches!(parts[0], "src" | "lib")) {
        return false;
    }
    let excluded = |lower: &str| {
        matches!(
            lower,
            "test"
                | "tests"
                | "testing"
                | "example"
                | "examples"
                | "demo"
                | "demos"
                | "docs"
                | "benchmarks"
                | "scripts"
                | "dist"
                | "build"
                | "coverage"
                | "node_modules"
                | "vendor"
                | "target"
                | "out"
        ) || lower.starts_with("test_")
            || lower.ends_with("_test")
    };
    parts.iter().enumerate().all(|(i, part)| {
        let lower = part.to_ascii_lowercase();
        let device = matches!(lower.as_str(), "con" | "prn" | "aux" | "nul")
            || (lower.len() == 4
                && (lower.starts_with("com") || lower.starts_with("lpt"))
                && matches!(lower.as_bytes()[3], b'1'..=b'9'));
        let identifier = if i + 1 == parts.len() {
            python_module_name(part)
        } else {
            part.len() <= 64
                && part.split('-').all(python_module_name)
                && !lower.split('-').any(excluded)
        };
        identifier && !device && !excluded(&lower)
    })
}

fn nested_javascript_paths(
    truncated: bool,
    entries: &[TreeEntry],
    query: &str,
    counts: &mut DiscoveryRejections,
) -> Vec<String> {
    if truncated || entries.len() > 256 {
        reject(
            counts,
            if truncated {
                "tree_truncated"
            } else {
                "tree_entry_limit"
            },
        );
        return vec![];
    }
    let mut seen = BTreeSet::new();
    let mut ranked = Vec::new();
    let terms = query
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|s| s.len() >= 3)
        .map(str::to_ascii_lowercase)
        .collect::<BTreeSet<_>>();
    for (path, kind, mode, size) in entries {
        if !path.contains('/') || !valid_javascript_entry(path) {
            continue;
        }
        if !seen.insert(path.to_ascii_lowercase()) {
            reject(counts, "ambiguous_tree_path");
            return vec![];
        }
        if kind != "blob" || mode != "100644" || *size == 0 || *size > 131072 {
            reject(counts, "nonregular_or_oversized_js_source");
            continue;
        }
        let lower = path.to_ascii_lowercase();
        let relevance = terms
            .iter()
            .filter(|term| {
                lower
                    .split(|c: char| !c.is_ascii_alphanumeric())
                    .any(|word| word == term.as_str())
            })
            .count();
        ranked.push((std::cmp::Reverse(relevance), path.clone()));
    }
    ranked.sort();
    if ranked.len() > 8 {
        counts.insert("js_probe_budget", ranked.len() - 8);
    }
    ranked.into_iter().take(8).map(|(_, path)| path).collect()
}

fn javascript_tree_paths(
    base: &str,
    pin: &str,
    query: &str,
    counts: &mut DiscoveryRejections,
) -> Result<Vec<String>, VerifiedRustError> {
    #[derive(Deserialize)]
    struct Inventory {
        truncated: bool,
        entries: Vec<TreeEntry>,
    }
    let raw = gh(&[
        "api",
        "--hostname",
        "github.com",
        &format!("{base}/git/trees/{pin}?recursive=1"),
        "--jq",
        "{truncated:.truncated,entries:(.tree[:257]|map([.path,.type,.mode,(.size//0)]))}",
    ])?;
    let inventory: Inventory = serde_json::from_str(&raw)?;
    Ok(nested_javascript_paths(
        inventory.truncated,
        &inventory.entries,
        query,
        counts,
    ))
}

#[path = "python_discovery_paths.rs"]
mod python_discovery_paths;
pub use python_discovery_paths::valid_python_entry;
use python_discovery_paths::{
    TreeEntry, candidate_paths_with_rejections, python_module_name, tree_root_license_present,
};

pub type DiscoveryRejections = std::collections::BTreeMap<&'static str, usize>;
fn reject(counts: &mut DiscoveryRejections, reason: &'static str) {
    *counts.entry(reason).or_insert(0) += 1;
}

fn python_tree_paths(
    base: &str,
    pin: &str,
    query: &str,
    module: Option<&str>,
    require_root_license: bool,
    counts: &mut DiscoveryRejections,
) -> Result<Vec<String>, VerifiedRustError> {
    #[derive(Deserialize)]
    struct Inventory {
        truncated: bool,
        entries: Vec<TreeEntry>,
    }
    // Reuse the pinned tree API; return at most 257 rows so an oversized
    // inventory is detectable without increasing the transport byte limit.
    let raw = gh(&[
        "api",
        "--hostname",
        "github.com",
        &format!("{base}/git/trees/{pin}?recursive=1"),
        "--jq",
        "{truncated:.truncated,entries:(.tree[:257]|map([.path,.type,.mode,(.size//0)]))}",
    ])?;
    let inventory: Inventory = serde_json::from_str(&raw)?;
    if require_root_license
        && !inventory.truncated
        && inventory.entries.len() <= 256
        && !tree_root_license_present(false, &inventory.entries)
    {
        reject(counts, "license_file_missing");
        return Ok(vec![]);
    }
    let (paths, rejections) =
        candidate_paths_with_rejections(inventory.truncated, &inventory.entries, query, module);
    for (reason, count) in rejections {
        *counts.entry(reason).or_insert(0) += count;
    }
    if paths.is_empty() {
        reject(counts, "no_eligible_tree_path");
    }
    Ok(paths)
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
    discover_public_process_git_with_rejections(
        query,
        language,
        limit,
        excluded,
        &mut DiscoveryRejections::new(),
    )
}

pub fn discover_public_process_git_with_rejections(
    query: &str,
    language: &str,
    limit: usize,
    excluded: &[String],
    counts: &mut DiscoveryRejections,
) -> Result<ProcessGitDiscovery, VerifiedRustError> {
    discover_public_process_git_ordered(
        query,
        language,
        limit,
        excluded,
        counts,
        ProcessSearchMode::General,
    )
}

/// One alternative metadata ordering; caller supplies ordinary validated terms,
/// never GitHub query operators. Recency is retrieval diversity, not trust.
pub fn discover_recent_python_description_git(
    query: &str,
    limit: usize,
    excluded: &[String],
    counts: &mut DiscoveryRejections,
) -> Result<ProcessGitDiscovery, VerifiedRustError> {
    let mut report = discover_public_process_git_ordered(
        query,
        "Python",
        limit,
        excluded,
        counts,
        ProcessSearchMode::RecentDescription,
    )?;
    // Resolve at most one registry probe per discovered repository. Never
    // substitute a package from another owner with the same project name.
    let mut releases = std::collections::BTreeMap::<String, Vec<ProcessGitCandidate>>::new();
    for candidate in &mut report.candidates {
        let Ok(repo) = GitHubRepository::parse(&candidate.repository) else {
            continue;
        };
        let key = repo.clone_url.to_ascii_lowercase();
        let alternatives = releases.entry(key).or_insert_with(|| {
            let name = repo.name.replace('-', " ");
            discover_pypi_process_git_for_repository(
                &name,
                5,
                excluded,
                counts,
                Some(&repo.clone_url),
            )
            .unwrap_or_else(|_| {
                reject(counts, "release_resolution_failed");
                vec![]
            })
        });
        if let Some(release) = alternatives.iter().find(|r| {
            r.entrypoint == candidate.entrypoint
                && r.repository.eq_ignore_ascii_case(&candidate.repository)
        }) {
            *candidate = release.clone();
        } else {
            reject(counts, "release_entrypoint_unresolved");
        }
    }
    Ok(report)
}

/// A bounded additional retrieval slice, not an admission rule. Existing
/// general searches still cover other sizes and allowed licenses.
pub fn discover_compact_javascript_description_git(
    query: &str,
    excluded: &[String],
    counts: &mut DiscoveryRejections,
) -> Result<ProcessGitDiscovery, VerifiedRustError> {
    discover_public_process_git_ordered(
        query,
        "JavaScript",
        8,
        excluded,
        counts,
        ProcessSearchMode::CompactDescription,
    )
}

fn predicate_search_terms(query: &str) -> Option<(String, String)> {
    let phrase = query.strip_prefix("is ")?;
    let words = phrase.split_whitespace().collect::<Vec<_>>();
    if !(2..=5).contains(&words.len())
        || !words
            .iter()
            .all(|w| (2..=24).contains(&w.len()) && w.bytes().all(|b| b.is_ascii_lowercase()))
        || phrase.len() > 61
    {
        return None;
    }
    Some((words.join(" "), format!("is{}", words.join(""))))
}

// Separate bounded route for libraries embedded in larger repositories.
// A matching basename is a retrieval hint, never an admission decision.
fn predicate_source_paths(
    truncated: bool,
    total: usize,
    entries: &[TreeEntry],
    symbol: &str,
    counts: &mut DiscoveryRejections,
) -> Vec<String> {
    if truncated || total > 2048 || entries.len() > 16 || entries.len() > total {
        reject(counts, "tree_entry_limit");
        return vec![];
    }
    let mut seen = BTreeSet::new();
    let mut paths = Vec::new();
    for (path, kind, mode, size) in entries {
        if !seen.insert(path.to_ascii_lowercase()) {
            reject(counts, "ambiguous_tree_path");
            return vec![];
        }
        let name = path.rsplit('/').next().and_then(|p| p.strip_suffix(".js"));
        if !path.contains('/')
            || !valid_javascript_entry(path)
            || name.is_none_or(|n| n.to_ascii_lowercase().replace('_', "") != symbol)
            || kind != "blob"
            || mode != "100644"
            || !(1..=131072).contains(size)
        {
            reject(counts, "nonregular_or_oversized_js_source");
            continue;
        }
        paths.push(path.clone());
    }
    paths.sort();
    paths
}

fn predicate_tree_paths(
    base: &str,
    pin: &str,
    query: &str,
    counts: &mut DiscoveryRejections,
) -> Result<Vec<String>, VerifiedRustError> {
    #[derive(Deserialize)]
    struct Inventory {
        truncated: bool,
        total: usize,
        entries: Vec<TreeEntry>,
    }
    let (_, symbol) = predicate_search_terms(query)
        .ok_or_else(|| VerifiedRustError::Unsafe("invalid predicate source query".into()))?;
    // The symbol contains only lowercase ASCII letters. Keep the filtered
    // response under the existing metadata byte bound, detecting overflow.
    let filter = format!(
        r#"{{truncated:.truncated,total:(.tree|length),entries:([.tree[]|select((.path|endswith(".js")) and ((.path|split("/")|last|sub("\\.js$";"")|ascii_downcase|gsub("_";""))=="{symbol}"))|[.path,.type,.mode,(.size//0)]][:17])}}"#
    );
    let raw = gh(&[
        "api",
        "--hostname",
        "github.com",
        &format!("{base}/git/trees/{pin}?recursive=1"),
        "--jq",
        &filter,
    ])?;
    let inventory: Inventory = serde_json::from_str(&raw)?;
    Ok(predicate_source_paths(
        inventory.truncated,
        inventory.total,
        &inventory.entries,
        &symbol,
        counts,
    ))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ProcessSearchMode {
    General,
    RecentDescription,
    CompactDescription,
    ReadmePredicate,
}

/// One bounded README phrase search for a requirement-grounded named predicate.
/// Public metadata and pinned-source observations remain advisory.
pub fn discover_javascript_readme_predicate_git(
    query: &str,
    excluded: &[String],
    counts: &mut DiscoveryRejections,
) -> Result<ProcessGitDiscovery, VerifiedRustError> {
    discover_public_process_git_ordered(
        query,
        "JavaScript",
        3,
        excluded,
        counts,
        ProcessSearchMode::ReadmePredicate,
    )
}

fn discover_public_process_git_ordered(
    query: &str,
    language: &str,
    limit: usize,
    excluded: &[String],
    counts: &mut DiscoveryRejections,
    mode: ProcessSearchMode,
) -> Result<ProcessGitDiscovery, VerifiedRustError> {
    let names = process_entrypoints(language)?;
    let recent_description = mode == ProcessSearchMode::RecentDescription;
    let compact_description = mode == ProcessSearchMode::CompactDescription;
    let readme_source = mode == ProcessSearchMode::ReadmePredicate;
    let max_limit = if compact_description { 8 } else { 5 };
    if !valid_query(query) || !(1..=max_limit).contains(&limit) {
        return Err(VerifiedRustError::Unsafe(
            "invalid process search query or limit".into(),
        ));
    }
    let search = format!(
        "{} language:{} is:public {}",
        query.trim(),
        language,
        if compact_description {
            "size:<=256 in:description license:mit"
        } else if recent_description {
            "size:<=1024 in:description"
        } else {
            "size:<=1024"
        }
    );
    let search = if readme_source {
        let (phrase, _) = predicate_search_terms(query)
            .ok_or_else(|| VerifiedRustError::Unsafe("invalid predicate source query".into()))?;
        format!("\"{phrase}\" in:readme language:JavaScript is:public size:1025..32768")
    } else {
        search
    };
    let query_arg = format!("q={search}");
    let mut args = vec![
        "api",
        "--hostname",
        "github.com",
        "--method",
        "GET",
        "search/repositories",
        "-f",
        &query_arg,
        "-f",
        "per_page=10",
        "--jq",
        "{incomplete_results,items:(.items|map({html_url,private,archived,language,size,description,license:(.license|if .==null then null else {spdx_id} end)}))}",
    ];
    if recent_description {
        args.extend(["-f", "sort=updated", "-f", "order=desc"]);
    } else if readme_source {
        args.extend(["-f", "sort=stars", "-f", "order=desc"]);
    }
    let raw = gh(&args)?;
    let page: ProcessPage = serde_json::from_str(&raw)?;
    let mut candidates = vec![];
    let mut examined = 0;
    let mut failures = 0;
    let mut seen = BTreeSet::new();
    for hit in page
        .items
        .into_iter()
        .take(if readme_source { 5 } else { 10 })
    {
        if candidates.len() >= limit {
            break;
        }
        examined += 1;
        let Ok(repo) = GitHubRepository::parse(&hit.html_url) else {
            reject(counts, "invalid_repository");
            continue;
        };
        if hit.private || hit.archived || hit.language.as_deref() != Some(language) {
            reject(counts, "repository_policy");
            continue;
        }
        if hit.size > if readme_source { 32768 } else { 1024 } {
            reject(counts, "repository_size");
            continue;
        }
        if excluded.iter().any(|o| o.eq_ignore_ascii_case(&repo.owner)) {
            reject(counts, "excluded_owner");
            continue;
        }
        if !seen.insert(repo.clone_url.to_ascii_lowercase()) {
            reject(counts, "duplicate_repository");
            continue;
        }
        let Some(license) = hit.license.map(|l| l.spdx_id).filter(|s| {
            matches!(
                s.as_str(),
                "MIT" | "Apache-2.0" | "BSD-2-Clause" | "BSD-3-Clause" | "ISC"
            )
        }) else {
            reject(counts, "license_not_allowed_or_missing");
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
            // In advisory Python discovery the bounded pinned tree already
            // supplies root license evidence. Keep the legacy path for
            // construction, JavaScript, and standalone metadata callers.
            let reuse_python_tree = language == "Python"
                && !readme_source
                && crate::external_discovery::PublicMetadataBudget::remaining().is_some();
            let entries: Vec<RootEntry> = if reuse_python_tree {
                Vec::new()
            } else {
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
                    reject(counts, "license_file_missing");
                    return Ok(vec![]);
                }
                entries
            };
            let description = hit
                .description
                .as_deref()
                .unwrap_or("")
                .chars()
                .filter(|c| !c.is_control())
                .take(240)
                .collect::<String>();
            let paths = if readme_source {
                predicate_tree_paths(&base, pin, query, counts)?
            } else if language == "Python" {
                python_tree_paths(&base, pin, query, None, reuse_python_tree, counts)?
            } else {
                let conventional = names
                    .iter()
                    .filter(|name| {
                        entries.iter().any(|e| {
                            e.name == **name
                                && e.kind == "file"
                                && e.size > 0
                                && e.size <= 128 * 1024
                        })
                    })
                    .map(|name| (*name).to_owned())
                    .collect::<Vec<_>>();
                if conventional.is_empty()
                    && entries
                        .iter()
                        .any(|e| e.kind == "dir" && matches!(e.name.as_str(), "src" | "lib"))
                {
                    javascript_tree_paths(&base, pin, query, counts)?
                } else {
                    conventional
                }
            };
            if paths.is_empty() {
                reject(counts, "no_candidate_path");
            }
            let mut found = Vec::new();
            for path in paths {
                let candidate = ProcessGitCandidate {
                    repository: repo.clone_url.clone(),
                    commit: pin.into(),
                    language: language.into(),
                    entrypoint: path,
                    description: description.clone(),
                    declared_license: license.clone(),
                };
                // In Python, do not spend the result budget on a file with
                // no callable/protocol marker. This is only advisory.
                if (language != "Python" && !candidate.entrypoint.contains('/'))
                    || candidate.inspect_protocol().is_ok_and(|h| {
                        h.direct_json_process_hint
                            || (h.library_export_marker && !h.stdin_marker && !h.stdout_marker)
                    })
                {
                    found.push(candidate);
                    if found.len() >= limit {
                        break;
                    }
                } else {
                    reject(counts, "protocol_not_eligible_or_unavailable");
                }
            }
            Ok(found)
        })();
        match result {
            Ok(mut found) => {
                candidates.append(&mut found);
                candidates.truncate(limit);
            }
            Err(_) => {
                failures += 1;
                reject(counts, "repository_inspection_failed");
            }
        }
    }
    if page.incomplete_results {
        reject(counts, "search_incomplete");
    }
    if examined == 0 {
        reject(counts, "no_repository_results");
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
    let cached = cached_metadata(vec!["npm".into(), path.into()], || {
        let raw = bounded_command(&mut cmd, "public npm metadata")?;
        let _: serde_json::Value = serde_json::from_str(&raw)?;
        Ok(CachedMetadata::Present(raw))
    })?;
    match cached {
        CachedMetadata::Present(raw) => Ok(serde_json::from_str(&raw)?),
        CachedMetadata::NotFound => Err(VerifiedRustError::Dependency(
            "unexpected npm cache status".into(),
        )),
    }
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
// PyPI's numeric release identifiers need not be three-component SemVer.
// Keep the existing SemVer-compatible cases and admit only bounded numeric
// dotted releases in addition, without rewriting the actual release tag.
fn pypi_release_version(s: &str) -> bool {
    npm_version(s)
        || (!s.is_empty()
            && s.len() <= 64
            && s.split('.').count() <= 8
            && s.split('.')
                .all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit())))
}

// Legacy registry links are metadata hints, never transport URLs. Upgrade
// only an exact, ordinary github.com owner/repository identity to HTTPS;
// the standard repository parser remains the final admission boundary.
fn pypi_repository(s: &str) -> Option<GitHubRepository> {
    if let Some(rest) = s.strip_prefix("http://github.com/") {
        let path = rest.strip_suffix('/').unwrap_or(rest);
        let mut parts = path.split('/');
        let owner = parts.next()?;
        let name = parts.next()?;
        if parts.next().is_some()
            || [owner, name].iter().any(|part| {
                part.is_empty()
                    || matches!(*part, "." | "..")
                    || !part
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
            })
        {
            return None;
        }
        return GitHubRepository::parse(&format!("https://github.com/{path}")).ok();
    }
    registry_repo(s)
}

#[path = "npm_release_identity.rs"]
mod npm_release_identity;

pub fn discover_npm_process_git(
    query: &str,
    limit: usize,
    excluded: &[String],
) -> Result<Vec<ProcessGitCandidate>, VerifiedRustError> {
    discover_npm_process_git_with_rejections(
        query,
        limit,
        excluded,
        &mut DiscoveryRejections::new(),
    )
}

pub fn discover_npm_process_git_with_rejections(
    query: &str,
    limit: usize,
    excluded: &[String],
    counts: &mut DiscoveryRejections,
) -> Result<Vec<ProcessGitCandidate>, VerifiedRustError> {
    discover_npm_process_git_with_reviewed_tags(
        query,
        limit,
        excluded,
        counts,
        &|_, _| false,
        &mut Vec::new(),
    )
}

/// A matching tag is review evidence only, not registry artifact provenance.
#[derive(Debug, Clone, Serialize)]
pub struct NpmReleaseTagHint {
    pub repository: String,
    pub package: String,
    pub version: String,
    pub registry_commit: String,
    pub tag_commit: String,
    pub entrypoint: String,
    pub declared_license: String,
    pub execution_authorized: bool,
}

pub fn discover_npm_process_git_with_reviewed_tags(
    query: &str,
    limit: usize,
    excluded: &[String],
    counts: &mut DiscoveryRejections,
    independently_reviewed: &dyn Fn(&str, &str) -> bool,
    tag_hints: &mut Vec<NpmReleaseTagHint>,
) -> Result<Vec<ProcessGitCandidate>, VerifiedRustError> {
    discover_npm_process_git_window(
        query,
        limit,
        excluded,
        counts,
        independently_reviewed,
        tag_hints,
        None,
    )
}

/// One bounded wider search of public metadata for an already-reviewed
/// repository. The query is requirement-derived, never an approval identity.
/// Only returned registry rows are inspected; all existing source checks
/// remain mandatory. This is discovery, not execution authorization.
pub fn discover_reviewed_npm_process_git_context(
    query: &str,
    limit: usize,
    excluded: &[String],
    counts: &mut DiscoveryRejections,
    independently_reviewed: &dyn Fn(&str, &str) -> bool,
    tag_hints: &mut Vec<NpmReleaseTagHint>,
    reviewed_repository: &dyn Fn(&str) -> bool,
) -> Result<Vec<ProcessGitCandidate>, VerifiedRustError> {
    discover_npm_process_git_window(
        query,
        limit,
        excluded,
        counts,
        independently_reviewed,
        tag_hints,
        Some(reviewed_repository),
    )
}

fn discover_npm_process_git_window(
    query: &str,
    limit: usize,
    excluded: &[String],
    counts: &mut DiscoveryRejections,
    independently_reviewed: &dyn Fn(&str, &str) -> bool,
    tag_hints: &mut Vec<NpmReleaseTagHint>,
    reviewed_repository: Option<&dyn Fn(&str) -> bool>,
) -> Result<Vec<ProcessGitCandidate>, VerifiedRustError> {
    if !valid_query(query) || !(1..=5).contains(&limit) {
        return Err(VerifiedRustError::Unsafe(
            "invalid npm discovery query".into(),
        ));
    }
    let window = if reviewed_repository.is_some() { 16 } else { 8 };
    let search = npm_metadata(&format!(
        "-/v1/search?text={}&size={window}",
        query.trim().replace(' ', "%20")
    ))?;
    let mut out = vec![];
    let Some(rows) = search["objects"].as_array() else {
        return Ok(out);
    };
    for row in rows.iter().take(window) {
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
        // Avoid expensive Git inspection for unrelated rows in the wider
        // window. Repository membership does not establish an approved pin.
        if reviewed_repository.is_some_and(|contains| !contains(&repo.clone_url)) {
            continue;
        }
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
        // Registry gitHead is a hint; do not present a mismatched source manifest
        // as the exact published release. This does not prove tarball equivalence.
        let Some(manifest) = gh(&[
            "api",
            "--hostname",
            "github.com",
            "-H",
            "Accept: application/vnd.github.raw+json",
            &format!("{base}/contents/package.json?ref={pin}"),
        ])
        .ok()
        .and_then(|raw| serde_json::from_str::<serde_json::Value>(&raw).ok()) else {
            reject(counts, "pinned_manifest_unavailable");
            continue;
        };
        let manifest_matches = |manifest: &serde_json::Value| {
            !manifest.get("main").is_some_and(|v| !v.is_string())
                && npm_release_identity::matches_release(
                    name,
                    version,
                    entry,
                    manifest["name"].as_str(),
                    manifest["version"].as_str(),
                    manifest["main"].as_str(),
                )
        };
        let mut chosen_pin = pin.to_owned();
        let mut recovered = false;
        if !manifest_matches(&manifest) {
            reject(counts, "pinned_manifest_identity_mismatch");
            // Bound recovery to the two conventional exact release tags.
            // Never substitute HEAD or infer a revision from a description.
            let pins = [format!("v{version}"), version.to_owned()]
                .iter()
                .filter_map(|tag| {
                    gh(&[
                        "api",
                        "--hostname",
                        "github.com",
                        &format!("{base}/commits/{tag}"),
                        "--jq",
                        ".sha",
                    ])
                    .ok()
                })
                .map(|raw| raw.trim().to_owned())
                .collect::<Vec<_>>();
            let Some(tag_pin) = npm_release_identity::unique_release_tag(&pins)
                .filter(|p| !p.eq_ignore_ascii_case(pin))
            else {
                reject(counts, "release_tag_missing_or_ambiguous");
                continue;
            };
            let Some(tag_manifest) = gh(&[
                "api",
                "--hostname",
                "github.com",
                "-H",
                "Accept: application/vnd.github.raw+json",
                &format!("{base}/contents/package.json?ref={tag_pin}"),
            ])
            .ok()
            .and_then(|raw| serde_json::from_str::<serde_json::Value>(&raw).ok()) else {
                reject(counts, "release_tag_manifest_unavailable");
                continue;
            };
            if !manifest_matches(&tag_manifest) {
                reject(counts, "release_tag_manifest_mismatch");
                continue;
            }
            let tag_license = gh(&[
                "api",
                "--hostname",
                "github.com",
                &format!("{base}/license?ref={tag_pin}"),
                "--jq",
                ".license.spdx_id",
            ])
            .ok();
            if tag_license.as_deref().map(str::trim) != Some(license) {
                reject(counts, "release_tag_license_mismatch");
                continue;
            }
            // Review evidence is explicitly non-authorizing, even for a matching tag.
            // Keep at most 16 distinct hints per caller's discovery slot.
            if tag_hints.len() < 16
                && !tag_hints.iter().any(|h| {
                    h.repository.eq_ignore_ascii_case(&canonical.clone_url)
                        && h.tag_commit == tag_pin
                        && h.package == name
                        && h.version == version
                })
            {
                tag_hints.push(NpmReleaseTagHint {
                    repository: canonical.clone_url.clone(),
                    package: name.into(),
                    version: version.into(),
                    registry_commit: pin.into(),
                    tag_commit: tag_pin.clone(),
                    entrypoint: entry.into(),
                    declared_license: license.into(),
                    execution_authorized: false,
                });
            }
            if !independently_reviewed(&canonical.clone_url, &tag_pin) {
                reject(counts, "release_tag_requires_independent_review");
                continue;
            }
            chosen_pin = tag_pin;
            recovered = true;
        }
        if reviewed_repository.is_some()
            && !independently_reviewed(&canonical.clone_url, &chosen_pin)
        {
            reject(counts, "context_release_requires_independent_review");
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
            commit: chosen_pin,
            language: "JavaScript".into(),
            entrypoint: entry.into(),
            description: if recovered {
                format!(
                    "npm {name}@{version} (independently reviewed release-tag source; artifact equivalence unverified): {description}"
                )
            } else {
                format!("npm {name}@{version}: {description}")
            },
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
    #[ignore = "requires live public registry and GitHub metadata"]
    fn live_description_recovery_prefers_matching_registry_release() {
        let mut counts = DiscoveryRejections::new();
        let report =
            discover_recent_python_description_git("numbers words english", 3, &[], &mut counts)
                .unwrap();
        let found = report.candidates.iter().any(|c| {
            c.repository
                .eq_ignore_ascii_case("https://github.com/RealAoss/spelledout.git")
                && c.commit == "f3353e0eb89c4ff48dca89fda8641050c93ce88c"
                && c.entrypoint == "src/spelledout/api.py"
        });
        println!("candidates={:?}, rejections={counts:?}", report.candidates);
        assert!(
            found,
            "expected pinned release candidate rather than repository HEAD"
        );
    }

    #[test]
    #[ignore = "requires live public npm and GitHub metadata"]
    fn live_npm_parser_query_resolves_exact_registry_revision() {
        let mut counts = DiscoveryRejections::new();
        let candidates =
            discover_npm_process_git_with_rejections("parse int", 3, &[], &mut counts).unwrap();
        println!("candidates={candidates:?}, rejections={counts:?}");
        assert!(
            candidates.iter().any(|c| {
                c.repository
                    .eq_ignore_ascii_case("https://github.com/bendrucker/parse-int.git")
                    && c.commit == "65aa75418551570a249817ab1b6fe103441ad6da"
                    && c.entrypoint == "index.js"
            }),
            "exact registry-pinned candidate absent"
        );
    }

    #[test]
    #[ignore = "requires live public PyPI and GitHub metadata"]
    fn live_pypi_short_release_and_legacy_repository_link() {
        let mut counts = DiscoveryRejections::new();
        let candidates =
            discover_pypi_process_git_with_rejections("python serpente", 3, &[], &mut counts)
                .unwrap();
        println!("candidates={candidates:?}, rejections={counts:?}");
        assert!(
            candidates.iter().any(|c| c
                .repository
                .eq_ignore_ascii_case("https://github.com/jcarbaugh/python-serpente.git")
                && c.commit == "33f19c7a26a1a71698238278b7d2e3e22f6bb782"
                && c.entrypoint == "serpente.py"),
            "exact release candidate absent"
        );
    }

    #[test]
    #[ignore = "requires live public GitHub and npm metadata; no execution"]
    fn live_nested_word_count_candidate_admission_diagnostic() {
        let mut counts = DiscoveryRejections::new();
        let report = discover_public_process_git_with_rejections(
            "eleventy plugin wordcount extended",
            "JavaScript",
            5,
            &[],
            &mut counts,
        )
        .unwrap();
        println!(
            "WORD_COUNT_GITHUB_REPORT {}",
            serde_json::to_string(&report).unwrap()
        );
        println!("WORD_COUNT_GITHUB_REJECTIONS {counts:?}");
        let mut npm_counts = DiscoveryRejections::new();
        let candidates = discover_npm_process_git_with_rejections(
            "eleventy plugin wordcount extended",
            5,
            &[],
            &mut npm_counts,
        )
        .unwrap();
        println!(
            "WORD_COUNT_NPM_REPORT {}",
            serde_json::to_string(&candidates).unwrap()
        );
        println!("WORD_COUNT_NPM_REJECTIONS {npm_counts:?}");
        // The expected identity is used only for independent validation.
        assert!(
            report.candidates.iter().chain(candidates.iter()).any(|c| c
                .repository
                .eq_ignore_ascii_case(
                    "https://github.com/tenheadedlion/eleventy-plugin-wordcount-extended.git"
                )
                && c.commit == "8aaf74859a8d7546c12d6d3ede226781d17ac195"
                && c.entrypoint == "src/wordcount.js"),
            "nested scalar callable absent from native discovery"
        );
    }

    #[test]
    fn nested_javascript_source_paths_reject_unsafe_and_generated_entries() {
        assert!(valid_process_entry("JavaScript", "src/parsing/count.js"));
        assert!(valid_process_entry(
            "JavaScript",
            "src/math/number-check/isEven.js"
        ));
        assert!(valid_process_entry("JavaScript", "lib/normalize.js"));
        assert!(valid_process_entry("JavaScript", "index.js"));
        for path in [
            "src/../index.js",
            "src//count.js",
            "/src/count.js",
            "src\\count.js",
            "src/%2e%2e/count.js",
            "src/count.js?ref=x",
            "src/CON.js",
            "src/NUL/count.js",
            "src/tests/count.js",
            "src/unit-tests/count.js",
            "src/test-fixtures/count.js",
            "src/check--number/count.js",
            "src/number-check/CON.js",
            "src/test_count.js",
            "src/count.test.js",
            "src/examples/count.js",
            "src/dist/count.js",
            "dist/index.js",
            "node_modules/index.js",
            "src/a/b/c/d/count.js",
            "src/.hidden/count.js",
        ] {
            assert!(!valid_process_entry("JavaScript", path), "{path}");
        }
    }

    #[test]
    fn predicate_source_route_keeps_exact_basenames_and_fails_closed_on_bounds() {
        let file = |p: &str| (p.to_owned(), "blob".into(), "100644".into(), 24);
        let rows = vec![
            file("src/math/number-check/isEvenNumber.js"),
            file("src/math/is_even_number.js"),
            file("src/unit-tests/isEvenNumber.js"),
            file("src/math/isOddNumber.js"),
            (
                "src/math/unsafe/isEvenNumber.js".into(),
                "blob".into(),
                "120000".into(),
                24,
            ),
        ];
        let mut counts = DiscoveryRejections::new();
        assert_eq!(
            predicate_search_terms("is even number"),
            Some(("even number".into(), "isevennumber".into()))
        );
        for bad in [
            "is number",
            "is even number repo:x",
            "is even number\" in:readme",
            "check even number",
        ] {
            assert!(predicate_search_terms(bad).is_none());
        }
        assert_eq!(
            predicate_source_paths(false, 900, &rows, "isevennumber", &mut counts),
            vec![
                "src/math/is_even_number.js",
                "src/math/number-check/isEvenNumber.js"
            ]
        );
        assert!(predicate_source_paths(true, 900, &rows, "isevennumber", &mut counts).is_empty());
        assert!(predicate_source_paths(false, 2049, &rows, "isevennumber", &mut counts).is_empty());
        assert!(
            predicate_source_paths(
                false,
                900,
                &vec![file("src/a/isEvenNumber.js"); 17],
                "isevennumber",
                &mut counts
            )
            .is_empty()
        );
        assert!(
            predicate_source_paths(
                false,
                900,
                &[file("src/a/isEvenNumber.js"), file("src/A/isEvenNumber.js")],
                "isevennumber",
                &mut counts
            )
            .is_empty()
        );
    }

    #[test]
    #[ignore = "live GitHub metadata and pinned source inspection; does not execute candidates"]
    fn live_readme_predicate_recovers_qualified_source() {
        let mut counts = DiscoveryRejections::new();
        let result =
            discover_javascript_readme_predicate_git("is power of two", &[], &mut counts).unwrap();
        for candidate in &result.candidates {
            println!(
                "PINNED {} {} {}",
                candidate.repository, candidate.commit, candidate.entrypoint
            );
        }
        assert!(result.candidates.iter().any(|c| {
            c.repository
                .eq_ignore_ascii_case("https://github.com/trekhleb/javascript-algorithms.git")
                && c.commit == "85293e3e2b88f4d2ce330d956b139cf628aa1e82"
                && c.entrypoint == "src/algorithms/math/is-power-of-two/isPowerOfTwo.js"
        }));
    }

    #[test]
    fn nested_javascript_inventory_requires_bounded_regular_unambiguous_sources() {
        let file = |p: &str| (p.to_owned(), "blob".into(), "100644".into(), 24);
        let entries = vec![
            file("src/other.js"),
            file("src/count.js"),
            file("src/tests/count.js"),
            file("dist/count.js"),
            ("src/link.js".into(), "blob".into(), "120000".into(), 24),
            (
                "src/large.js".into(),
                "blob".into(),
                "100644".into(),
                131073,
            ),
        ];
        let mut counts = DiscoveryRejections::new();
        assert_eq!(
            nested_javascript_paths(false, &entries, "count words", &mut counts),
            vec!["src/count.js", "src/other.js"]
        );
        assert!(nested_javascript_paths(true, &entries, "count", &mut counts).is_empty());
        assert!(
            nested_javascript_paths(
                false,
                &vec![file("src/count.js"); 257],
                "count",
                &mut counts
            )
            .is_empty()
        );
        assert!(
            nested_javascript_paths(
                false,
                &[file("src/count.js"), file("src/Count.js")],
                "count",
                &mut counts
            )
            .is_empty()
        );
        let many = (0..12)
            .map(|i| file(&format!("src/mod{i}.js")))
            .collect::<Vec<_>>();
        assert_eq!(
            nested_javascript_paths(false, &many, "count", &mut counts).len(),
            8
        );
    }

    #[test]
    fn pypi_metadata_normalizes_numeric_release_and_only_safe_legacy_github_urls() {
        for release in ["2.0", "1", "2026.12.6", "1.2.3", "1.2.3-beta.1"] {
            assert!(pypi_release_version(release), "{release}");
        }
        for release in [
            "",
            ".",
            "1..2",
            "../2",
            "1/2",
            "1.2?ref=x",
            "1.2#tag",
            "1.2.3.4.5.6.7.8.9",
        ] {
            assert!(!pypi_release_version(release), "{release}");
        }
        assert!(!npm_version("2.0"));
        assert_eq!(
            pypi_repository("http://github.com/example/project/")
                .unwrap()
                .clone_url,
            "https://github.com/example/project.git"
        );
        for url in [
            "http://github.com.evil.example/example/project",
            "http://github.com/example/project?ref=x",
            "http://github.com/example/project#x",
            "http://github.com/example/../project",
            "http://github.com/example/%2e%2e/project",
            "http://github.com/example/project/extra",
            "http://github.com/example/project\\evil",
            "http://github.com:80/example/project",
            "http://user@github.com/example/project",
        ] {
            assert!(pypi_repository(url).is_none(), "{url}");
        }
        assert!(registry_repo("http://github.com/example/project").is_none());
    }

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
    discover_pypi_process_git_with_rejections(
        query,
        limit,
        excluded,
        &mut DiscoveryRejections::new(),
    )
}

pub fn discover_pypi_process_git_with_rejections(
    query: &str,
    limit: usize,
    excluded: &[String],
    counts: &mut DiscoveryRejections,
) -> Result<Vec<ProcessGitCandidate>, VerifiedRustError> {
    discover_pypi_process_git_for_repository(query, limit, excluded, counts, None)
}

fn discover_pypi_process_git_for_repository(
    query: &str,
    limit: usize,
    excluded: &[String],
    counts: &mut DiscoveryRejections,
    expected_repo: Option<&str>,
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
            reject(counts, "invalid_package_name");
            continue;
        }
        let raw = match pypi_metadata(&name) {
            Ok(CachedMetadata::Present(raw)) => raw,
            Ok(CachedMetadata::NotFound) => {
                reject(counts, "registry_package_not_found");
                continue;
            }
            Err(_) => {
                reject(counts, "registry_metadata_unavailable");
                continue;
            }
        };
        let Ok(meta) = serde_json::from_str::<serde_json::Value>(&raw) else {
            reject(counts, "registry_metadata_invalid");
            continue;
        };
        let info = &meta["info"];
        let Some(version) = info["version"].as_str().filter(|v| pypi_release_version(v)) else {
            reject(counts, "release_version_invalid");
            continue;
        };
        let Some(project) = info["name"].as_str() else {
            reject(counts, "package_identity_missing");
            continue;
        };
        if project.to_ascii_lowercase().replace('_', "-") != name {
            reject(counts, "package_identity_mismatch");
            continue;
        }
        let Some(urls) = info["project_urls"].as_object() else {
            reject(counts, "repository_link_missing");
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
            .filter_map(|(_, v)| v.as_str().and_then(pypi_repository))
            .next();
        let Some(repo) = repo else {
            reject(counts, "repository_link_missing");
            continue;
        };
        if expected_repo.is_some_and(|expected| !repo.clone_url.eq_ignore_ascii_case(expected)) {
            reject(counts, "registry_repository_identity_mismatch");
            continue;
        }
        if excluded.iter().any(|o| o.eq_ignore_ascii_case(&repo.owner)) {
            reject(counts, "excluded_owner");
            continue;
        }
        let base = format!("repos/{}/{}", repo.owner, repo.name);
        let Some(repo_info) = gh(&["api", "--hostname", "github.com", &base])
            .ok()
            .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
        else {
            reject(counts, "repository_metadata_unavailable");
            continue;
        };
        if repo_info["private"] != false || repo_info["archived"] != false {
            reject(counts, "repository_policy");
            continue;
        }
        if repo_info["size"].as_u64().is_none_or(|s| s > 1024) {
            reject(counts, "repository_size");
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
            reject(counts, "release_pin_unavailable");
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
            reject(counts, "license_not_allowed_or_missing");
            continue;
        };
        let module = name.trim_start_matches("python-").replace('-', "_");
        if !python_module_name(&module) {
            reject(counts, "invalid_module_name");
            continue;
        }
        let paths = python_tree_paths(&base, &pin, query, Some(&module), false, counts)?;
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
            } else {
                reject(counts, "protocol_not_eligible_or_unavailable");
            }
            if out.len() >= limit {
                return Ok(out);
            }
        }
    }
    Ok(out)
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
    #[serde(default)]
    pub declared_name: Option<String>,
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
    python_unary_inventory(path, source, false)
}

/// Separate advisory inventory for explicitly annotated, synchronous, plain
/// Python functions. Never broaden the legacy scalar API selector.
pub fn inspect_python_text_list_source(path: &str, source: &str) -> Vec<PublicUnaryApi> {
    if source.len() > 128 * 1024 {
        return vec![];
    }
    python_unary_inventory(path, source, true)
        .into_iter()
        .filter(|api| api.output == "text_list" && api.input == "text")
        .collect()
}

fn python_unary_inventory(
    path: &str,
    source: &str,
    include_text_lists: bool,
) -> Vec<PublicUnaryApi> {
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
    let mut candidates = Vec::new();
    for node in root.named_children(&mut cursor) {
        if node.kind() == "function_definition" {
            candidates.push((None, false, node));
        } else if node.kind() == "class_definition" {
            let Some(class) = node.child_by_field_name("name").and_then(text) else {
                continue;
            };
            if !api_identifier(class) || node.child_by_field_name("superclasses").is_some() {
                continue;
            }
            let Some(body) = node.child_by_field_name("body") else {
                continue;
            };
            let mut walk = body.walk();
            let members = body.named_children(&mut walk).collect::<Vec<_>>();
            let plain_name =
                |n: tree_sitter::Node<'_>| n.child_by_field_name("name").and_then(text);
            let initializers = members
                .iter()
                .filter(|&&n| {
                    n.kind() == "function_definition" && plain_name(n) == Some("__init__")
                })
                .collect::<Vec<_>>();
            let no_argument_init = initializers.len() == 1
                && {
                    let init = *initializers[0];
                    text(init).is_some_and(|v| v.trim_start().starts_with("def "))
                        && init
                            .child_by_field_name("parameters")
                            .is_some_and(|params| {
                                let mut walk = params.walk();
                                let args = params
                                    .named_children(&mut walk)
                                    .filter(|n| n.kind() != "comment")
                                    .collect::<Vec<_>>();
                                args.len() == 1
                                    && args[0].kind() == "identifier"
                                    && text(args[0]) == Some("self")
                            })
                }
                && members.iter().all(|&n| {
                    let direct = if n.kind() == "decorated_definition" {
                        n.child_by_field_name("definition")
                    } else {
                        Some(n)
                    };
                    direct.and_then(plain_name).is_none_or(|name| {
                        !name.starts_with("__")
                            || name == "__init__" && n.kind() == "function_definition"
                    })
                });
            for member in members {
                if no_argument_init && member.kind() == "function_definition" {
                    candidates.push((Some(class), true, member));
                    continue;
                }
                if member.kind() != "decorated_definition" {
                    continue;
                }
                let mut walk = member.walk();
                let decorators = member
                    .named_children(&mut walk)
                    .filter(|n| n.kind() == "decorator")
                    .collect::<Vec<_>>();
                if decorators.len() != 1
                    || text(decorators[0]).map(str::trim) != Some("@staticmethod")
                {
                    continue;
                }
                if let Some(method) = member.child_by_field_name("definition") {
                    candidates.push((Some(class), false, method));
                }
            }
        }
    }
    let mut found = candidates
        .into_iter()
        .filter_map(|(class, instance, node)| {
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
            let args = if instance {
                if args
                    .first()
                    .is_none_or(|n| n.kind() != "identifier" || text(*n) != Some("self"))
                {
                    return None;
                }
                &args[1..]
            } else {
                &args[..]
            };
            // The scalar bridge supplies one positional argument. Python can
            // bind it even if later positional parameters have defaults.
            if args.is_empty()
                || args.len() > 8
                || !matches!(args[0].kind(), "identifier" | "typed_parameter")
                || text(args[0])?.trim_start().starts_with('*')
                || args[1..].iter().enumerate().any(|(i, arg)| {
                    let defaulted =
                        matches!(arg.kind(), "default_parameter" | "typed_default_parameter");
                    // A final keyword dictionary can remain empty. Positional
                    // variadics and additional required parameters remain refused.
                    let empty_options = i + 2 == args.len()
                        && matches!(arg.kind(), "dictionary_splat_pattern" | "typed_parameter")
                        && text(*arg).is_some_and(|v| v.trim_start().starts_with("**"));
                    !defaulted && !empty_options
                })
            {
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
                let annotation = text(args[0].child_by_field_name("type")?)?;
                if let Some(kind) = scalar(annotation) {
                    kind
                } else {
                    // Only a unique supported scalar alternative plus simple,
                    // non-JSON alternatives can establish an input type.
                    let mut supported = None;
                    for part in annotation.split('|').map(str::trim) {
                        if let Some(kind) = scalar(part) {
                            if supported.replace(kind).is_some() {
                                return None;
                            }
                        } else if !matches!(part, "bytes" | "None") {
                            return None;
                        }
                    }
                    supported?
                }
            };
            let output = if let Some(r) = node.child_by_field_name("return_type") {
                let annotation = text(r)?;
                if include_text_lists
                    && class.is_none()
                    && input == "text"
                    && matches!(
                        annotation
                            .chars()
                            .filter(|c| !c.is_ascii_whitespace())
                            .collect::<String>()
                            .as_str(),
                        "list[str]" | "List[str]" | "typing.List[str]"
                    )
                {
                    "text_list"
                } else {
                    scalar(annotation)?
                }
            } else {
                "unknown"
            };
            let body = node.child_by_field_name("body")?;
            // A generator is not a synchronous scalar-returning callable.
            // Ignore nested scope bodies, but examine their defaults/decorators.
            let mut pending = vec![body];
            while let Some(current) = pending.pop() {
                if current.kind() == "yield" {
                    return None;
                }
                let nested_body = if matches!(
                    current.kind(),
                    "function_definition" | "lambda" | "class_definition"
                ) {
                    current.child_by_field_name("body")
                } else {
                    None
                };
                let mut cursor = current.walk();
                pending.extend(
                    current
                        .named_children(&mut cursor)
                        .filter(|child| Some(*child) != nested_body),
                );
            }
            Some(PublicUnaryApi {
                path: path.into(),
                symbol: class.map_or_else(|| name.to_owned(), |class| format!("{class}.{name}")),
                declared_name: None,
                input: input.into(),
                output: output.into(),
                implementation_terms: bounded_api_terms(text(body)?),
                documentation: String::new(),
            })
        })
        .take(129)
        .collect::<Vec<_>>();
    if found.len() > 128 {
        return vec![];
    }
    let mut counts = std::collections::BTreeMap::new();
    for api in &found {
        *counts.entry(api.symbol.clone()).or_insert(0usize) += 1;
    }
    found.retain(|api| counts[&api.symbol] == 1);
    found
}
// Narrow generic adapter: one public synchronous unary function, one AsRef
// bound, concrete owned scalar result. No model-generated type expressions.
fn rust_asref_unary_apis(source: &str) -> Vec<PublicUnaryApi> {
    let mut parser = tree_sitter::Parser::new();
    if parser
        .set_language(&tree_sitter_rust::LANGUAGE.into())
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
    let compact = |s: &str| s.chars().filter(|c| !c.is_whitespace()).collect::<String>();
    let mut cursor = root.walk();
    root.named_children(&mut cursor)
        .filter_map(|node| {
            if node.kind() != "function_item" {
                return None;
            }
            let name = node.child_by_field_name("name")?;
            if source.get(node.start_byte()..name.start_byte())?.trim() != "pub fn" {
                return None;
            }
            let symbol = text(name)?;
            if !api_identifier(symbol) {
                return None;
            }
            let args = node.child_by_field_name("parameters")?;
            let result = node.child_by_field_name("return_type")?;
            let body = node.child_by_field_name("body")?;
            if !source
                .get(result.end_byte()..body.start_byte())?
                .trim()
                .is_empty()
            {
                return None;
            }
            let out = text(result)?;
            if !matches!(out, "String" | "i64" | "bool") {
                return None;
            }
            let mut walk = args.walk();
            let params = args.named_children(&mut walk).collect::<Vec<_>>();
            if params.len() != 1 || params[0].kind() != "parameter" {
                return None;
            }
            let pat = params[0].child_by_field_name("pattern")?;
            if pat.kind() != "identifier" {
                return None;
            }
            let ty = compact(text(params[0].child_by_field_name("type")?)?);
            let generics = compact(source.get(name.end_byte()..args.start_byte())?);
            let bound = if generics.is_empty() {
                ty.strip_prefix("impl")?.to_owned()
            } else {
                let (t, b) = generics
                    .strip_prefix('<')?
                    .strip_suffix('>')?
                    .split_once(':')?;
                if !api_identifier(t) || ty != t {
                    return None;
                }
                b.to_owned()
            };
            let input = match bound.as_str() {
                "AsRef<str>" => "AsRef<str>",
                "AsRef<[u8]>" => "AsRef<[u8]>",
                _ => return None,
            };
            let code = text(body)?;
            if code.contains("todo!") || code.contains("unimplemented!") {
                return None;
            }
            Some(PublicUnaryApi {
                path: "src/lib.rs".into(),
                symbol: symbol.into(),
                declared_name: None,
                input: input.into(),
                output: out.into(),
                implementation_terms: bounded_api_terms(code),
                documentation: String::new(),
            })
        })
        .take(16)
        .collect()
}
fn rust_unary_apis(source: &str) -> Vec<PublicUnaryApi> {
    let mut found = crate::api_discovery::top_level_git_scalar_paths(source)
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
                declared_name: None,
                input: args[0].clone(),
                output: out,
                implementation_terms: bounded_api_terms(&implementation),
                documentation: docs.chars().filter(|c| !c.is_control()).take(240).collect(),
            })
        })
        .take(16)
        .collect::<Vec<_>>();
    found.extend(rust_asref_unary_apis(source));
    let mut counts = std::collections::BTreeMap::new();
    for api in &found {
        *counts.entry(api.symbol.clone()).or_insert(0usize) += 1;
    }
    found.retain(|api| counts[&api.symbol] == 1);
    found.truncate(16);
    found
}
/// Recheck the exact selected source bytes after acquisition, without executing them.
pub fn inspect_unary_source(language: &str, path: &str, source: &str) -> Vec<PublicUnaryApi> {
    match language {
        "Python" if source.len() <= 128 * 1024 => python_unary_apis(path, source),
        "JavaScript" => composer_intelligence::inspect_js_unary_callables(source)
            .into_iter()
            .map(|api| PublicUnaryApi {
                path: path.into(),
                symbol: api.symbol,
                declared_name: api.declared_name,
                input: "unknown".into(),
                output: api.output.unwrap_or_else(|| "unknown".into()),
                implementation_terms: vec![api.parameter],
                documentation: String::new(),
            })
            .collect(),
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
            let first_package = if parts.len() >= 3 && parts[0] == "src" {
                2
            } else {
                1
            };
            for i in first_package..parts.len() {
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
    fn python_scalar_inventory_excludes_generators_but_keeps_nested_generators() {
        let apis = inspect_unary_source(
            "Python",
            "tokens.py",
            "def stream_words(s):\n    for word in s.split():\n        yield word\n\ndef forward(s):\n    yield from s\n\ndef normalize(s):\n    def tokens():\n        yield s\n    return ''.join(tokens())\n",
        );
        assert_eq!(
            apis.iter().map(|a| a.symbol.as_str()).collect::<Vec<_>>(),
            vec!["normalize"]
        );
    }
    #[test]
    fn unary_inventory_recovers_explicit_no_argument_instance_construction() {
        let apis = inspect_unary_source(
            "Python",
            "convert.py",
            "class Converter:\n    def __init__(self):\n        self.factor = 2\n    def convert(self, n: int) -> str:\n        return str(n * self.factor)\n    def stream(self, n):\n        yield n\nclass Required:\n    def __init__(self, seed):\n        self.seed=seed\n    def convert(self,n):\n        return n\nclass Implicit:\n    def convert(self,n):\n        return n\nclass Custom:\n    def __init__(self):\n        pass\n    def __new__(cls):\n        return object.__new__(cls)\n    def convert(self,n):\n        return n\n",
        );
        assert_eq!(
            apis.iter().map(|a| a.symbol.as_str()).collect::<Vec<_>>(),
            vec!["Converter.convert"]
        );
        assert_eq!(apis[0].input, "integer");
        assert_eq!(apis[0].output, "text");
    }
    #[test]
    fn unary_inventory_recovers_explicit_static_class_methods() {
        let apis = inspect_unary_source(
            "Python",
            "convert.py",
            "class Converter:\n    @staticmethod\n    def convert(n: int) -> str:\n        return str(n)\n    def instance(self, n):\n        return n\n    @classmethod\n    def factory(cls, n):\n        return cls()\n    @staticmethod\n    def stream(n):\n        yield n\n",
        );
        assert_eq!(
            apis.iter().map(|a| a.symbol.as_str()).collect::<Vec<_>>(),
            vec!["Converter.convert"]
        );
        assert_eq!(apis[0].input, "integer");
        assert_eq!(apis[0].output, "text");
    }
    #[test]
    fn unary_inventory_supports_optional_keyword_options_and_scalar_union_input() {
        let apis = inspect_unary_source(
            "Python",
            "src/garden/api.py",
            "def describe(n, locale='en', **options) -> str:\n    return str(n)\n\ndef clean(text: str | bytes, trim=True) -> str:\n    return str(text)\n\ndef ambiguous(n: int | str) -> str:\n    return str(n)\n\ndef ambiguous_result(n: int) -> str | bytes:\n    return str(n)\n\ndef required(n, locale):\n    return n\n\ndef variadic(n, *args):\n    return n\n\ndef keyword_required(n, *, locale):\n    return n\n",
        );
        assert_eq!(
            apis.iter()
                .map(|a| (a.symbol.as_str(), a.input.as_str(), a.output.as_str()))
                .collect::<Vec<_>>(),
            vec![("describe", "unknown", "text"), ("clean", "text", "text")]
        );
    }

    #[test]
    fn unary_inventory_accepts_defaulted_trailing_parameters() {
        let apis = inspect_unary_source(
            "Python",
            "convert.py",
            "def convert(n: int, locale: str = 'en') -> str:\n    return str(n)\n\ndef normalize(text: str, trim=True) -> str:\n    return text.strip()\n\ndef required(n, locale):\n    return n\n\ndef variadic(n, *args):\n    return n\n\ndef keyword_only(*, n):\n    return n\n",
        );
        assert_eq!(
            apis.iter().map(|a| a.symbol.as_str()).collect::<Vec<_>>(),
            vec!["convert", "normalize"]
        );
        assert_eq!(apis[0].input, "integer");
    }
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
    #[test]
    fn bounded_asref_specialization() {
        let source = r#"pub fn digest<T: AsRef<[u8]>>(v:T)->String{format!("{}",v.as_ref().len())}
pub fn text(v:impl AsRef<str>)->String{v.as_ref().to_owned()}
pub fn arbitrary<T>(v:T)->String{String::new()}
pub fn extra<T:AsRef<str>+Clone>(v:T)->String{v.as_ref().to_owned()}"#;
        let apis = rust_unary_apis(source);
        assert_eq!(apis.len(), 2);
        assert!(
            apis.iter()
                .any(|a| a.symbol == "digest" && a.input == "AsRef<[u8]>")
        );
        assert!(
            apis.iter()
                .any(|a| a.symbol == "text" && a.input == "AsRef<str>")
        );
    }
}

// Registry metadata is discovery evidence only: release source equivalence and
// approved archive digests are deliberately not asserted here.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RegistryRepositoryHint {
    pub registry: String,
    pub package: String,
    pub release: String,
    pub candidate: PublicComponentMetadata,
}
fn registry_name(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && s.as_bytes()[0].is_ascii_alphanumeric()
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
        && !s.contains("..")
}
fn registry_json(
    url: &str,
    query: Option<&str>,
) -> Result<Option<serde_json::Value>, VerifiedRustError> {
    let mut cmd = Command::new("curl");
    cmd.args([
        "--disable",
        "--proto",
        "=https",
        "--silent",
        "--show-error",
        "--max-time",
        "12",
        "--max-filesize",
        "120000",
        "--user-agent",
        "ComposerMetadata/1.0",
        "--write-out",
        "\n%{http_code}",
    ]);
    if let Some(q) = query {
        cmd.args([
            "--get",
            "--data-urlencode",
            &format!("q={q}"),
            "--data-urlencode",
            "per_page=4",
        ]);
    }
    cmd.arg(url);
    let output = bounded_command(&mut cmd, "registry metadata")?;
    let (body, status) = output
        .trim_end()
        .rsplit_once('\n')
        .ok_or_else(|| VerifiedRustError::Dependency("registry HTTP status absent".into()))?;
    if status == "404" {
        return Ok(None);
    }
    if status != "200" {
        return Err(VerifiedRustError::Dependency(format!(
            "registry HTTP status {status}"
        )));
    }
    Ok(Some(serde_json::from_str(body)?))
}
fn registry_candidate(
    repository: &str,
    language: &str,
) -> Result<Option<PublicComponentMetadata>, VerifiedRustError> {
    let Ok(repo) = GitHubRepository::parse(repository) else {
        return Ok(None);
    };
    let raw = gh(&[
        "api",
        "--hostname",
        "github.com",
        &format!("repos/{}/{}", repo.owner, repo.name),
        "--jq",
        "{repository:.html_url,language:.language,description:(.description//\"\"),declared_license:(.license.spdx_id//\"\"),private:.private,archived:.archived}",
    ])?;
    let row: serde_json::Value = serde_json::from_str(&raw)?;
    if row["private"] != false || row["archived"] != false || row["language"] != language {
        return Ok(None);
    }
    let mut candidate: PublicComponentMetadata = serde_json::from_value(row)?;
    if candidate.declared_license.is_empty()
        || candidate.declared_license == "NOASSERTION"
        || candidate.declared_license.len() > 80
    {
        return Ok(None);
    }
    let actual = GitHubRepository::parse(&candidate.repository)
        .map_err(|_| VerifiedRustError::Unsafe("invalid registry repository identity".into()))?;
    if !actual.clone_url.eq_ignore_ascii_case(&repo.clone_url) {
        return Ok(None);
    }
    candidate.repository = actual.clone_url;
    candidate.description = candidate
        .description
        .chars()
        .filter(|c| !c.is_control())
        .take(240)
        .collect();
    Ok(Some(candidate))
}
fn registry_rows(language: &str, value: &serde_json::Value) -> Vec<(String, String, String)> {
    if language == "Rust" {
        value["crates"]
            .as_array()
            .into_iter()
            .flatten()
            .take(4)
            .filter_map(|r| {
                let name = r["name"].as_str()?;
                let version = r["max_stable_version"].as_str()?;
                if !registry_name(name)
                    || semver::Version::parse(version).is_err()
                    || r["yanked"] == true
                {
                    return None;
                }
                Some((
                    name.into(),
                    version.into(),
                    r["repository"].as_str()?.into(),
                ))
            })
            .collect()
    } else {
        let info = &value["info"];
        let Some(name) = info["name"].as_str().filter(|n| registry_name(n)) else {
            return vec![];
        };
        let Some(version) = info["version"].as_str().filter(|v| registry_name(v)) else {
            return vec![];
        };
        let mut urls = Vec::new();
        if let Some(map) = info["project_urls"].as_object() {
            for (key, value) in map {
                if matches!(
                    key.to_ascii_lowercase().as_str(),
                    "source" | "source code" | "repository" | "github" | "code"
                ) && let Some(url) = value.as_str()
                {
                    urls.push(url);
                }
            }
        }
        if let Some(url) = info["home_page"].as_str() {
            urls.push(url);
        }
        urls.into_iter()
            .filter(|u| GitHubRepository::parse(u).is_ok())
            .take(2)
            .map(|url| (name.into(), version.into(), url.into()))
            .collect()
    }
}
/// Cargo keyword search and exact PyPI name probes. This is not a general
/// PyPI search (PyPI has no supported public search API). No archives executed.
pub fn registry_repository_hints(
    language: &str,
    terms: &[String],
) -> Result<Vec<RegistryRepositoryHint>, VerifiedRustError> {
    if !matches!(language, "Rust" | "Python")
        || terms.is_empty()
        || terms.len() > 4
        || terms.iter().any(|s| !registry_name(s))
    {
        return Err(VerifiedRustError::Unsafe(
            "invalid registry query budget or name".into(),
        ));
    }
    let mut rows = Vec::new();
    if language == "Rust" {
        if let Some(value) = registry_json("https://crates.io/api/v1/crates", Some(&terms[0]))? {
            rows.extend(registry_rows(language, &value));
        }
    } else {
        for name in terms.iter().take(3) {
            if let Some(value) = registry_json(&format!("https://pypi.org/pypi/{name}/json"), None)?
            {
                let canonical = |s: &str| s.to_ascii_lowercase().replace(['_', '.'], "-");
                rows.extend(
                    registry_rows(language, &value)
                        .into_iter()
                        .filter(|r| canonical(&r.0) == canonical(name)),
                );
            }
        }
    }
    let mut found = Vec::new();
    let mut seen = BTreeSet::new();
    for (package, release, repository) in rows.into_iter().take(4) {
        let Ok(repo) = GitHubRepository::parse(&repository) else {
            continue;
        };
        if !seen.insert(repo.clone_url.to_ascii_lowercase()) {
            continue;
        }
        if let Some(candidate) = registry_candidate(&repository, language)? {
            found.push(RegistryRepositoryHint {
                registry: if language == "Rust" {
                    "crates.io".into()
                } else {
                    "PyPI".into()
                },
                package,
                release,
                candidate,
            });
        }
    }
    Ok(found)
}
#[cfg(test)]
mod registry_hint_tests {
    use super::*;
    #[test]
    fn bounded_metadata_rows() {
        let rust = serde_json::json!({"crates":[{"name":"good","max_stable_version":"1.2.3","repository":"https://github.com/example/good","yanked":false},{"name":"bad/../x","max_stable_version":"1.0.0","repository":"https://github.com/example/bad"}]});
        assert_eq!(registry_rows("Rust", &rust).len(), 1);
        let python = serde_json::json!({"info":{"name":"some_pkg","version":"2.0","project_urls":{"Source":"https://github.com/example/library","Documentation":"https://example.com"}}});
        assert_eq!(
            registry_rows("Python", &python),
            vec![(
                "some_pkg".into(),
                "2.0".into(),
                "https://github.com/example/library".into()
            )]
        );
    }
    #[test]
    #[ignore = "live public registry and GitHub metadata"]
    fn live_registry_hints() {
        for (lang, name) in [("Rust", "sha256"), ("Python", "idna")] {
            let hints = registry_repository_hints(lang, &[name.into()]).unwrap();
            assert!(!hints.is_empty());
            println!("{}", serde_json::to_string(&hints).unwrap());
        }
    }
}

#[cfg(test)]
#[test]
fn text_list_inventory_is_separate_and_narrow() {
    let source = "def split(s: str) -> list[str]:\n    return s.split()\ndef scalar(s: str) -> str:\n    return s\ndef numbers(s: str) -> list[int]:\n    return []\ndef unknown(s) -> list[str]:\n    return []\ndef generator(s: str) -> list[str]:\n    yield s\nasync def later(s: str) -> list[str]:\n    return []\ndef required(s: str, x: int) -> list[str]:\n    return []\ndef optional(s: str) -> list[str] | None:\n    return []\ndef typed(s: str) -> typing.List[str]:\n    return []\n";
    let scalar = inspect_unary_source("Python", "tool.py", source);
    assert!(scalar.iter().all(|a| a.output != "text_list"));
    let projected = inspect_python_text_list_source("tool.py", source);
    assert_eq!(
        projected
            .iter()
            .map(|a| a.symbol.as_str())
            .collect::<Vec<_>>(),
        vec!["split", "typed"]
    );
    assert!(
        inspect_python_text_list_source(
            "tool.py",
            "def f(s: str) -> list[str]:\n return []\ndef f(s: str) -> str:\n return s\n"
        )
        .is_empty()
    );
}
