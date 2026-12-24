use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    fs,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};
use thiserror::Error;

const MAX_MANIFEST_FILES: usize = 2_000;
const MAX_MANIFEST_BYTES: u64 = 2_000_000;
const MAX_DIRECTORY_DEPTH: usize = 10;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DependencyEcosystem {
    Cargo,
    Npm,
    Python,
    Go,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DependencyKind {
    Runtime,
    Development,
    Build,
    Optional,
    Peer,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DependencyRequirement {
    pub ecosystem: DependencyEcosystem,
    pub name: String,
    pub requirement: String,
    pub kind: DependencyKind,
    pub source_manifest: PathBuf,
}

const LICENSE_POLICY_VERSION: u32 = 1;

/// Maximum nesting depth of parenthesized sub-expressions accepted by the
/// SPDX parsers. Deeper input is rejected as syntax-invalid rather than
/// recursing without bound on attacker-controlled manifest text.
const MAX_SPDX_PAREN_DEPTH: usize = 64;

/// Identifiers allowed by license policy version 1. Membership is a local
/// allowlist decision, not a legal determination.
const LICENSE_POLICY_ALLOWLIST: &[&str] = &[
    "0BSD",
    "Apache-2.0",
    "BSD-1-Clause",
    "BSD-2-Clause",
    "BSD-3-Clause",
    "BSL-1.0",
    "CC0-1.0",
    "ISC",
    "MIT",
    "MIT-0",
    "Unlicense",
    "Zlib",
];

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LicensePolicyVerdict {
    Allowed,
    #[default]
    ReviewRequired,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LicenseDeclaration {
    pub ecosystem: DependencyEcosystem,
    pub package_name: Option<String>,
    pub expression: String,
    pub source_manifest: PathBuf,
    /// Checks expression grammar only; identifier validity against the
    /// official SPDX License List is reported separately by the
    /// `identifiers_valid` and `policy_*` fields below. Not a legal
    /// conclusion.
    pub syntax_valid: bool,
    /// Whether every identifier in the expression is a current
    /// (non-deprecated) entry in the embedded SPDX snapshot, computed over
    /// all leaves independent of branch satisfiability. A policy evaluation
    /// result, not a legal conclusion.
    #[serde(default)]
    pub identifiers_valid: bool,
    /// Allowlist policy verdict (`policy_version`). `Allowed` only means the
    /// expression is satisfiable by allowlisted identifiers and every
    /// identifier is valid; it is never legal clearance and does not
    /// replace license review.
    #[serde(default)]
    pub policy_verdict: LicensePolicyVerdict,
    #[serde(default)]
    pub policy_version: u32,
    /// Diagnostic reason codes collected across all identifiers in the
    /// expression. Non-empty alone does not imply `review_required`: an OR
    /// branch satisfied by an allowlisted identifier may still carry
    /// diagnostics (e.g. `not_in_allowlist`) from its other branches.
    #[serde(default)]
    pub policy_reasons: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct DependencyInventory {
    pub manifests_inspected: Vec<PathBuf>,
    pub dependencies: Vec<DependencyRequirement>,
    pub license_declarations: Vec<LicenseDeclaration>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RequirementStatus {
    AlreadyPresent,
    NotDeclaredInTarget,
    DifferentConstraint,
}

#[derive(Debug, Error)]
pub enum DependencyError {
    #[error("manifest inventory filesystem operation failed: {0}")]
    Filesystem(#[from] std::io::Error),
    #[error("manifest is too large: {0}")]
    ManifestTooLarge(PathBuf),
}

pub(crate) fn discover_manifest_paths(root: &Path) -> Result<Vec<PathBuf>, DependencyError> {
    let mut output = BTreeSet::new();
    let mut pending = VecDeque::from([(PathBuf::new(), 0usize)]);

    while let Some((relative_dir, depth)) = pending.pop_front() {
        if depth > MAX_DIRECTORY_DEPTH {
            continue;
        }

        let absolute_dir = root.join(&relative_dir);
        let mut entries = fs::read_dir(&absolute_dir)?.collect::<Result<Vec<_>, _>>()?;
        entries.sort_by_key(|entry| entry.file_name());

        for entry in entries {
            let file_type = entry.file_type()?;
            if file_type.is_symlink() {
                continue;
            }

            let name = entry.file_name().to_string_lossy().into_owned();
            if file_type.is_dir() {
                if should_skip_directory(&name) {
                    continue;
                }
                pending.push_back((relative_dir.join(name), depth + 1));
                continue;
            }

            if file_type.is_file() && is_package_manifest(&name) {
                output.insert(relative_dir.join(name));
                if output.len() >= MAX_MANIFEST_FILES {
                    return Ok(output.into_iter().collect());
                }
            }
        }
    }

    Ok(output.into_iter().collect())
}

pub(crate) fn inventory_manifests(
    root: &Path,
    relative_paths: &[PathBuf],
) -> Result<DependencyInventory, DependencyError> {
    let mut inventory = DependencyInventory::default();

    for relative in relative_paths {
        if !is_safe_relative_path(relative) {
            inventory.warnings.push(format!(
                "Skipped unsafe manifest path '{}'.",
                relative.display()
            ));
            continue;
        }

        let path = root.join(relative);
        let metadata = fs::symlink_metadata(&path)?;
        if !metadata.file_type().is_file() {
            inventory.warnings.push(format!(
                "Skipped non-regular package manifest '{}'.",
                relative.display()
            ));
            continue;
        }
        if metadata.len() > MAX_MANIFEST_BYTES {
            return Err(DependencyError::ManifestTooLarge(relative.clone()));
        }

        let content = fs::read_to_string(&path)?;
        inventory.manifests_inspected.push(relative.clone());
        parse_manifest(relative, &content, &mut inventory);
    }

    inventory.dependencies.sort_by(|left, right| {
        left.ecosystem
            .cmp(&right.ecosystem)
            .then_with(|| {
                left.name
                    .to_ascii_lowercase()
                    .cmp(&right.name.to_ascii_lowercase())
            })
            .then_with(|| left.source_manifest.cmp(&right.source_manifest))
    });
    inventory.dependencies.dedup_by(|left, right| {
        left.ecosystem == right.ecosystem
            && left.name.eq_ignore_ascii_case(&right.name)
            && left.requirement == right.requirement
            && left.kind == right.kind
            && left.source_manifest == right.source_manifest
    });
    inventory.manifests_inspected.sort();
    Ok(inventory)
}

fn parse_manifest(relative: &Path, content: &str, inventory: &mut DependencyInventory) {
    match relative.file_name().and_then(|name| name.to_str()) {
        Some("Cargo.toml") => parse_cargo_manifest(relative, content, inventory),
        Some("package.json") => parse_npm_manifest(relative, content, inventory),
        Some("pyproject.toml") => parse_pyproject_manifest(relative, content, inventory),
        Some("requirements.txt") => parse_requirements(relative, content, inventory),
        Some("go.mod") => parse_go_mod(relative, content, inventory),
        _ => {}
    }
}

fn parse_cargo_manifest(relative: &Path, content: &str, inventory: &mut DependencyInventory) {
    let value: toml::Value = match toml::from_str(content) {
        Ok(value) => value,
        Err(error) => {
            inventory.warnings.push(format!(
                "Could not parse Cargo manifest '{}': {error}",
                relative.display()
            ));
            return;
        }
    };

    let package = value.get("package");
    let package_name = package
        .and_then(|table| table.get("name"))
        .and_then(toml::Value::as_str)
        .map(str::to_owned);

    if let Some(expression) = package
        .and_then(|table| table.get("license"))
        .and_then(toml::Value::as_str)
    {
        inventory.license_declarations.push(license_declaration(
            DependencyEcosystem::Cargo,
            package_name.clone(),
            expression,
            relative,
        ));
    }

    add_toml_dependency_table(
        value.get("dependencies"),
        DependencyKind::Runtime,
        relative,
        inventory,
    );
    add_toml_dependency_table(
        value.get("dev-dependencies"),
        DependencyKind::Development,
        relative,
        inventory,
    );
    add_toml_dependency_table(
        value.get("build-dependencies"),
        DependencyKind::Build,
        relative,
        inventory,
    );
    add_toml_dependency_table(
        value
            .get("workspace")
            .and_then(|table| table.get("dependencies")),
        DependencyKind::Runtime,
        relative,
        inventory,
    );

    if let Some(targets) = value.get("target").and_then(toml::Value::as_table) {
        for target in targets.values() {
            add_toml_dependency_table(
                target.get("dependencies"),
                DependencyKind::Runtime,
                relative,
                inventory,
            );
            add_toml_dependency_table(
                target.get("dev-dependencies"),
                DependencyKind::Development,
                relative,
                inventory,
            );
        }
    }
}

fn add_toml_dependency_table(
    table: Option<&toml::Value>,
    kind: DependencyKind,
    relative: &Path,
    inventory: &mut DependencyInventory,
) {
    let Some(table) = table.and_then(toml::Value::as_table) else {
        return;
    };

    for (name, value) in table {
        let requirement = if let Some(version) = value.as_str() {
            version.to_owned()
        } else if let Some(options) = value.as_table() {
            let mut parts = Vec::new();
            for key in ["version", "path", "git", "branch", "tag", "rev"] {
                if let Some(value) = options.get(key).and_then(toml::Value::as_str) {
                    parts.push(format!("{key}={value}"));
                }
            }
            parts.join(",")
        } else {
            String::new()
        };

        inventory.dependencies.push(DependencyRequirement {
            ecosystem: DependencyEcosystem::Cargo,
            name: name.clone(),
            requirement,
            kind,
            source_manifest: relative.to_path_buf(),
        });
    }
}

fn parse_npm_manifest(relative: &Path, content: &str, inventory: &mut DependencyInventory) {
    let value: serde_json::Value = match serde_json::from_str(content) {
        Ok(value) => value,
        Err(error) => {
            inventory.warnings.push(format!(
                "Could not parse package manifest '{}': {error}",
                relative.display()
            ));
            return;
        }
    };

    let package_name = value
        .get("name")
        .and_then(|value| value.as_str())
        .map(str::to_owned);
    if let Some(expression) = value.get("license").and_then(|value| value.as_str()) {
        inventory.license_declarations.push(license_declaration(
            DependencyEcosystem::Npm,
            package_name,
            expression,
            relative,
        ));
    }

    add_json_dependencies(
        value.get("dependencies"),
        DependencyKind::Runtime,
        relative,
        inventory,
    );
    add_json_dependencies(
        value.get("devDependencies"),
        DependencyKind::Development,
        relative,
        inventory,
    );
    add_json_dependencies(
        value.get("peerDependencies"),
        DependencyKind::Peer,
        relative,
        inventory,
    );
    add_json_dependencies(
        value.get("optionalDependencies"),
        DependencyKind::Optional,
        relative,
        inventory,
    );
}

fn add_json_dependencies(
    value: Option<&serde_json::Value>,
    kind: DependencyKind,
    relative: &Path,
    inventory: &mut DependencyInventory,
) {
    let Some(dependencies) = value.and_then(serde_json::Value::as_object) else {
        return;
    };

    for (name, value) in dependencies {
        inventory.dependencies.push(DependencyRequirement {
            ecosystem: DependencyEcosystem::Npm,
            name: name.clone(),
            requirement: value.as_str().unwrap_or_default().to_owned(),
            kind,
            source_manifest: relative.to_path_buf(),
        });
    }
}

fn parse_pyproject_manifest(relative: &Path, content: &str, inventory: &mut DependencyInventory) {
    let value: toml::Value = match toml::from_str(content) {
        Ok(value) => value,
        Err(error) => {
            inventory.warnings.push(format!(
                "Could not parse Python project manifest '{}': {error}",
                relative.display()
            ));
            return;
        }
    };

    let project = value.get("project");
    let package_name = project
        .and_then(|table| table.get("name"))
        .and_then(toml::Value::as_str)
        .map(str::to_owned);

    if let Some(expression) = project
        .and_then(|table| table.get("license"))
        .and_then(toml::Value::as_str)
    {
        inventory.license_declarations.push(license_declaration(
            DependencyEcosystem::Python,
            package_name,
            expression,
            relative,
        ));
    }

    if let Some(dependencies) = project
        .and_then(|table| table.get("dependencies"))
        .and_then(toml::Value::as_array)
    {
        for dependency in dependencies.iter().filter_map(toml::Value::as_str) {
            if let Some((name, requirement)) = parse_pep508_name(dependency) {
                inventory.dependencies.push(DependencyRequirement {
                    ecosystem: DependencyEcosystem::Python,
                    name,
                    requirement,
                    kind: DependencyKind::Runtime,
                    source_manifest: relative.to_path_buf(),
                });
            }
        }
    }

    if let Some(optional) = project
        .and_then(|table| table.get("optional-dependencies"))
        .and_then(toml::Value::as_table)
    {
        for group in optional.values().filter_map(toml::Value::as_array) {
            for dependency in group.iter().filter_map(toml::Value::as_str) {
                if let Some((name, requirement)) = parse_pep508_name(dependency) {
                    inventory.dependencies.push(DependencyRequirement {
                        ecosystem: DependencyEcosystem::Python,
                        name,
                        requirement,
                        kind: DependencyKind::Optional,
                        source_manifest: relative.to_path_buf(),
                    });
                }
            }
        }
    }
}

fn parse_pep508_name(value: &str) -> Option<(String, String)> {
    let value = value.trim();
    let name_end = value
        .find(|character: char| {
            !(character.is_ascii_alphanumeric() || matches!(character, '-' | '_' | '.'))
        })
        .unwrap_or(value.len());
    if name_end == 0 {
        return None;
    }
    let name = value[..name_end].to_owned();
    Some((name, value[name_end..].trim().to_owned()))
}

fn parse_requirements(relative: &Path, content: &str, inventory: &mut DependencyInventory) {
    for (line_number, raw_line) in content.lines().enumerate() {
        let line = raw_line.split('#').next().unwrap_or_default().trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with('-') || line.contains("://") || line.contains(" @ ") {
            inventory.warnings.push(format!(
                "Requirement at {}:{} uses an option or direct URL and needs manual review: {}",
                relative.display(),
                line_number + 1,
                line
            ));
            continue;
        }
        if let Some((name, requirement)) = parse_pep508_name(line) {
            inventory.dependencies.push(DependencyRequirement {
                ecosystem: DependencyEcosystem::Python,
                name,
                requirement,
                kind: DependencyKind::Runtime,
                source_manifest: relative.to_path_buf(),
            });
        }
    }
}

fn parse_go_mod(relative: &Path, content: &str, inventory: &mut DependencyInventory) {
    let mut in_require_block = false;
    for (line_number, raw_line) in content.lines().enumerate() {
        let line = raw_line.split("//").next().unwrap_or_default().trim();
        if line.is_empty() {
            continue;
        }
        if line == "require (" {
            in_require_block = true;
            continue;
        }
        if in_require_block && line == ")" {
            in_require_block = false;
            continue;
        }

        let requirement_line = if in_require_block {
            Some(line)
        } else {
            line.strip_prefix("require ")
        };
        let Some(requirement_line) = requirement_line else {
            continue;
        };

        let mut parts = requirement_line.split_whitespace();
        let Some(name) = parts.next() else {
            continue;
        };
        let Some(version) = parts.next() else {
            inventory.warnings.push(format!(
                "Malformed Go dependency at {}:{}.",
                relative.display(),
                line_number + 1
            ));
            continue;
        };

        inventory.dependencies.push(DependencyRequirement {
            ecosystem: DependencyEcosystem::Go,
            name: name.to_owned(),
            requirement: version.to_owned(),
            kind: DependencyKind::Runtime,
            source_manifest: relative.to_path_buf(),
        });
    }
}

fn license_declaration(
    ecosystem: DependencyEcosystem,
    package_name: Option<String>,
    expression: &str,
    relative: &Path,
) -> LicenseDeclaration {
    let syntax_valid = is_spdx_expression_syntactically_valid(expression);
    // Fail closed when the legacy syntax parser accepts an expression the
    // policy evaluator rejects (or the expression is syntax-invalid): the
    // declaration must never panic on untrusted manifest text.
    let (identifiers_valid, policy_verdict, policy_reasons) = if syntax_valid {
        match evaluate_spdx_policy(expression) {
            Some(evaluation) => (
                evaluation.identifiers_valid,
                evaluation.verdict,
                evaluation.reasons,
            ),
            None => (
                false,
                LicensePolicyVerdict::ReviewRequired,
                vec!["syntax_invalid".to_owned()],
            ),
        }
    } else {
        (
            false,
            LicensePolicyVerdict::ReviewRequired,
            vec!["syntax_invalid".to_owned()],
        )
    };
    LicenseDeclaration {
        ecosystem,
        package_name,
        expression: expression.trim().to_owned(),
        source_manifest: relative.to_path_buf(),
        syntax_valid,
        identifiers_valid,
        policy_verdict,
        policy_version: LICENSE_POLICY_VERSION,
        policy_reasons,
    }
}

struct SpdxPolicyEvaluation {
    identifiers_valid: bool,
    verdict: LicensePolicyVerdict,
    reasons: Vec<String>,
}

/// One evaluated sub-expression. `allowed` means satisfiable by allowlisted
/// identifiers; `identifiers_valid` and `reasons` aggregate over every leaf
/// in the sub-expression, so an OR node keeps diagnostics and invalid
/// identifiers from branches that did not satisfy it.
#[derive(Clone)]
struct SpdxPolicyNode {
    allowed: bool,
    identifiers_valid: bool,
    reasons: BTreeSet<String>,
}

impl SpdxPolicyNode {
    fn combine(self, other: Self, allowed: bool) -> Self {
        Self {
            allowed,
            identifiers_valid: self.identifiers_valid && other.identifiers_valid,
            reasons: self.reasons.union(&other.reasons).cloned().collect(),
        }
    }
}

fn evaluate_spdx_identifier(raw: &str) -> SpdxPolicyNode {
    let has_or_later_suffix = raw.ends_with('+');
    let base = raw.strip_suffix('+').unwrap_or(raw);
    let mut reasons = BTreeSet::new();
    if has_or_later_suffix {
        reasons.insert("or_later_suffix_present".to_owned());
    }
    if raw == "NOASSERTION"
        || raw.starts_with("LicenseRef-")
        || raw.contains(":LicenseRef-")
        || raw.starts_with("DocumentRef-")
    {
        reasons.insert("unknown_identifier".to_owned());
        return SpdxPolicyNode {
            allowed: false,
            identifiers_valid: false,
            reasons,
        };
    }
    if crate::spdx_ids::is_deprecated_license_id(raw)
        || crate::spdx_ids::is_deprecated_license_id(base)
    {
        reasons.insert("deprecated_identifier".to_owned());
        return SpdxPolicyNode {
            allowed: false,
            identifiers_valid: false,
            reasons,
        };
    }
    if !crate::spdx_ids::is_known_license_id(base) {
        reasons.insert("unknown_identifier".to_owned());
        return SpdxPolicyNode {
            allowed: false,
            identifiers_valid: false,
            reasons,
        };
    }
    if LICENSE_POLICY_ALLOWLIST.binary_search(&base).is_ok() {
        SpdxPolicyNode {
            allowed: true,
            identifiers_valid: true,
            reasons,
        }
    } else {
        reasons.insert("not_in_allowlist".to_owned());
        SpdxPolicyNode {
            allowed: false,
            identifiers_valid: true,
            reasons,
        }
    }
}

fn evaluate_spdx_policy(expression: &str) -> Option<SpdxPolicyEvaluation> {
    let tokens = tokenize_spdx(expression);
    if tokens.is_empty() {
        return None;
    }
    let mut parser = SpdxPolicyParser {
        tokens,
        index: 0,
        depth: 0,
    };
    let node = parser.parse_or()?;
    if parser.index != parser.tokens.len() {
        return None;
    }
    let verdict = if node.allowed && node.identifiers_valid {
        LicensePolicyVerdict::Allowed
    } else {
        LicensePolicyVerdict::ReviewRequired
    };
    Some(SpdxPolicyEvaluation {
        identifiers_valid: node.identifiers_valid,
        verdict,
        reasons: node.reasons.into_iter().collect(),
    })
}

// Two parsers are retained deliberately: the legacy `SpdxParser` below
// preserves the established `syntax_valid` behaviour, while this parser
// evaluates the allowlist policy in the same grammar pass. They share the
// tokenizer and the depth cap; `license_declaration` fails closed if they
// ever disagree, and a corpus test pins their acceptance equivalence.
struct SpdxPolicyParser {
    tokens: Vec<String>,
    index: usize,
    depth: usize,
}

impl SpdxPolicyParser {
    fn peek(&self) -> Option<&str> {
        self.tokens.get(self.index).map(String::as_str)
    }

    fn consume(&mut self, expected: &str) -> bool {
        if self.peek() == Some(expected) {
            self.index += 1;
            true
        } else {
            false
        }
    }

    fn parse_or(&mut self) -> Option<SpdxPolicyNode> {
        let mut node = self.parse_and()?;
        while self.consume("OR") {
            let other = self.parse_and()?;
            let allowed = node.allowed || other.allowed;
            node = node.combine(other, allowed);
        }
        Some(node)
    }

    fn parse_and(&mut self) -> Option<SpdxPolicyNode> {
        let mut node = self.parse_with()?;
        while self.consume("AND") {
            let other = self.parse_with()?;
            let allowed = node.allowed && other.allowed;
            node = node.combine(other, allowed);
        }
        Some(node)
    }

    fn parse_with(&mut self) -> Option<SpdxPolicyNode> {
        let mut node = self.parse_primary()?;
        if self.consume("WITH") {
            let exception = self.consume_identifier()?;
            let known = crate::spdx_ids::is_known_exception_id(&exception);
            if !known {
                node.reasons.insert("unknown_exception".to_owned());
            }
            node.identifiers_valid = node.identifiers_valid && known;
        }
        Some(node)
    }

    fn parse_primary(&mut self) -> Option<SpdxPolicyNode> {
        if self.consume("(") {
            self.depth += 1;
            if self.depth > MAX_SPDX_PAREN_DEPTH {
                return None;
            }
            let node = self.parse_or()?;
            self.depth -= 1;
            if self.consume(")") { Some(node) } else { None }
        } else {
            let identifier = self.consume_identifier()?;
            Some(evaluate_spdx_identifier(&identifier))
        }
    }

    fn consume_identifier(&mut self) -> Option<String> {
        let value = self.peek()?.to_owned();
        if matches!(value.as_str(), "AND" | "OR" | "WITH" | "(" | ")") || value.is_empty() {
            return None;
        }
        self.index += 1;
        Some(value)
    }
}

fn is_spdx_expression_syntactically_valid(expression: &str) -> bool {
    let tokens = tokenize_spdx(expression);
    if tokens.is_empty() {
        return false;
    }
    let mut parser = SpdxParser {
        tokens,
        index: 0,
        depth: 0,
    };
    parser.parse_or() && parser.index == parser.tokens.len()
}

fn tokenize_spdx(expression: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();

    for character in expression.chars() {
        match character {
            '(' | ')' => {
                if !current.is_empty() {
                    tokens.push(std::mem::take(&mut current));
                }
                tokens.push(character.to_string());
            }
            character if character.is_whitespace() => {
                if !current.is_empty() {
                    tokens.push(std::mem::take(&mut current));
                }
            }
            character
                if character.is_ascii_alphanumeric()
                    || matches!(character, '-' | '.' | '+' | ':') =>
            {
                current.push(character);
            }
            _ => return Vec::new(),
        }
    }

    if !current.is_empty() {
        tokens.push(current);
    }
    tokens
}

struct SpdxParser {
    tokens: Vec<String>,
    index: usize,
    depth: usize,
}

impl SpdxParser {
    fn peek(&self) -> Option<&str> {
        self.tokens.get(self.index).map(String::as_str)
    }

    fn consume(&mut self, expected: &str) -> bool {
        if self.peek() == Some(expected) {
            self.index += 1;
            true
        } else {
            false
        }
    }

    fn parse_or(&mut self) -> bool {
        if !self.parse_and() {
            return false;
        }
        while self.consume("OR") {
            if !self.parse_and() {
                return false;
            }
        }
        true
    }

    fn parse_and(&mut self) -> bool {
        if !self.parse_with() {
            return false;
        }
        while self.consume("AND") {
            if !self.parse_with() {
                return false;
            }
        }
        true
    }

    fn parse_with(&mut self) -> bool {
        if !self.parse_primary() {
            return false;
        }
        if self.consume("WITH") {
            return self.consume_identifier();
        }
        true
    }

    fn parse_primary(&mut self) -> bool {
        if self.consume("(") {
            self.depth += 1;
            if self.depth > MAX_SPDX_PAREN_DEPTH {
                return false;
            }
            let valid = self.parse_or() && self.consume(")");
            self.depth -= 1;
            valid
        } else {
            self.consume_identifier()
        }
    }

    fn consume_identifier(&mut self) -> bool {
        let Some(value) = self.peek() else {
            return false;
        };
        if matches!(value, "AND" | "OR" | "WITH" | "(" | ")") || value.is_empty() {
            return false;
        }
        self.index += 1;
        true
    }
}

/// One `[[package]]` entry of a resolved Cargo lockfile.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CargoLockPackage {
    pub name: String,
    pub version: String,
    pub source: Option<String>,
    /// Raw dependency references exactly as written in the lockfile, e.g.
    /// `serde`, `serde 1.0.0`, or `serde 1.0.0 (registry+https://…)`.
    pub dependencies: Vec<String>,
}

impl CargoLockPackage {
    fn id(&self) -> String {
        format!("{} {}", self.name, self.version)
    }
}

/// Closure analysis of an already-resolved `Cargo.lock`. This reports what
/// the lockfile says; it never selects versions (Cargo's solver already ran)
/// and never authorizes any package. Workspace roots are the source-less
/// package entries.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CargoLockClosureReport {
    pub packages: Vec<CargoLockPackage>,
    pub roots: Vec<String>,
    pub direct_dependencies: Vec<String>,
    pub transitive_dependencies: Vec<String>,
    pub unreachable_packages: Vec<String>,
    /// Names locked at more than one distinct version.
    pub duplicate_names: BTreeMap<String, Vec<String>>,
    /// `parent -> reference` entries with no matching locked package.
    pub unresolved_references: Vec<String>,
}

const MAX_CARGO_LOCK_BYTES: usize = 1_048_576;
const MAX_CARGO_LOCK_PACKAGES: usize = 10_000;

/// Analyze bounded Cargo.lock text. Errors are plain strings: this is a
/// reporting helper, matching `compile_json_adapter`'s contract.
pub fn analyze_cargo_lock(text: &str) -> Result<CargoLockClosureReport, String> {
    if text.len() > MAX_CARGO_LOCK_BYTES {
        return Err("Cargo.lock exceeds size bound".into());
    }
    let lock: toml::Value = toml::from_str(text).map_err(|e| e.to_string())?;
    let entries = lock
        .get("package")
        .and_then(toml::Value::as_array)
        .ok_or("Cargo.lock has no packages")?;
    if entries.is_empty() || entries.len() > MAX_CARGO_LOCK_PACKAGES {
        return Err("Cargo.lock package count out of bounds".into());
    }
    let mut packages = Vec::with_capacity(entries.len());
    for entry in entries {
        let name = entry
            .get("name")
            .and_then(toml::Value::as_str)
            .ok_or("Cargo.lock package missing name")?
            .to_owned();
        let version = entry
            .get("version")
            .and_then(toml::Value::as_str)
            .ok_or("Cargo.lock package missing version")?
            .to_owned();
        let source = entry
            .get("source")
            .and_then(toml::Value::as_str)
            .map(str::to_owned);
        let dependencies = entry
            .get("dependencies")
            .and_then(toml::Value::as_array)
            .map(|ds| {
                ds.iter()
                    .filter_map(toml::Value::as_str)
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default();
        packages.push(CargoLockPackage {
            name,
            version,
            source,
            dependencies,
        });
    }
    let by_name_version: BTreeMap<(&str, &str), usize> = packages
        .iter()
        .enumerate()
        .map(|(i, p)| ((p.name.as_str(), p.version.as_str()), i))
        .collect();
    let mut by_name: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for (i, p) in packages.iter().enumerate() {
        by_name.entry(p.name.as_str()).or_default().push(i);
    }
    let resolve = |raw: &str| -> Option<usize> {
        let mut parts = raw.split(' ');
        let name = parts.next()?;
        match parts.next() {
            Some(version) => by_name_version.get(&(name, version)).copied(),
            None => by_name
                .get(name)
                .and_then(|hits| hits.first().filter(|_| hits.len() == 1).copied()),
        }
    };
    let roots: Vec<usize> = packages
        .iter()
        .enumerate()
        .filter(|(_, p)| p.source.is_none())
        .map(|(i, _)| i)
        .collect();
    let mut reachable = BTreeSet::from_iter(roots.iter().copied());
    let mut direct = BTreeSet::new();
    let mut unresolved = BTreeSet::new();
    let mut queue: VecDeque<usize> = roots.iter().copied().collect();
    while let Some(i) = queue.pop_front() {
        for raw in &packages[i].dependencies {
            match resolve(raw) {
                Some(j) => {
                    if roots.contains(&i) {
                        direct.insert(j);
                    }
                    if reachable.insert(j) {
                        queue.push_back(j);
                    }
                }
                None => {
                    unresolved.insert(format!("{} -> {}", packages[i].id(), raw));
                }
            }
        }
    }
    let ids = |set: &BTreeSet<usize>| -> Vec<String> {
        let mut ids: Vec<String> = set.iter().map(|&i| packages[i].id()).collect();
        ids.sort();
        ids
    };
    let root_set: BTreeSet<usize> = roots.iter().copied().collect();
    let transitive: BTreeSet<usize> = reachable
        .iter()
        .filter(|i| !root_set.contains(*i) && !direct.contains(*i))
        .copied()
        .collect();
    let unreachable: BTreeSet<usize> = (0..packages.len())
        .filter(|i| !reachable.contains(i))
        .collect();
    let mut versions_by_name: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for p in &packages {
        versions_by_name
            .entry(p.name.clone())
            .or_default()
            .insert(p.version.clone());
    }
    let duplicate_names: BTreeMap<String, Vec<String>> = versions_by_name
        .into_iter()
        .filter(|(_, versions)| versions.len() > 1)
        .map(|(name, versions)| (name, versions.into_iter().collect()))
        .collect();
    Ok(CargoLockClosureReport {
        roots: packages
            .iter()
            .filter(|p| p.source.is_none())
            .map(CargoLockPackage::id)
            .collect(),
        direct_dependencies: ids(&direct),
        transitive_dependencies: ids(&transitive),
        unreachable_packages: ids(&unreachable),
        duplicate_names,
        unresolved_references: unresolved.into_iter().collect(),
        packages,
    })
}

fn is_package_manifest(name: &str) -> bool {
    matches!(
        name,
        "Cargo.toml" | "package.json" | "pyproject.toml" | "requirements.txt" | "go.mod"
    )
}

fn should_skip_directory(name: &str) -> bool {
    matches!(
        name,
        ".git"
            | ".next"
            | ".turbo"
            | ".venv"
            | "node_modules"
            | "target"
            | "vendor"
            | "dist"
            | "build"
            | ".composer"
            | "__pycache__"
    ) || name.starts_with('.')
}

fn is_safe_relative_path(path: &Path) -> bool {
    !path.as_os_str().is_empty()
        && !path.is_absolute()
        && path
            .components()
            .all(|component| matches!(component, std::path::Component::Normal(_)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn declaration_for(expression: &str) -> LicenseDeclaration {
        license_declaration(
            DependencyEcosystem::Cargo,
            None,
            expression,
            Path::new("Cargo.toml"),
        )
    }

    #[test]
    fn parses_spdx_boolean_expressions_and_evaluates_policy() {
        assert!(is_spdx_expression_syntactically_valid("MIT OR Apache-2.0"));
        assert!(is_spdx_expression_syntactically_valid(
            "MIT AND (BSD-2-Clause OR Apache-2.0)"
        ));
        assert!(is_spdx_expression_syntactically_valid(
            "GPL-3.0-only WITH Classpath-exception-2.0"
        ));
        assert!(!is_spdx_expression_syntactically_valid("MIT OR"));
        assert!(!is_spdx_expression_syntactically_valid("MIT && Apache-2.0"));
        assert!(!is_spdx_expression_syntactically_valid("(MIT"));
    }

    #[test]
    fn license_policy_allows_or_of_allowlisted_identifiers() {
        let declaration = declaration_for("MIT OR Apache-2.0");
        assert!(declaration.syntax_valid);
        assert!(declaration.identifiers_valid);
        assert_eq!(declaration.policy_verdict, LicensePolicyVerdict::Allowed);
        assert_eq!(declaration.policy_version, 1);
        assert!(declaration.policy_reasons.is_empty());
    }

    #[test]
    fn license_policy_requires_review_for_and_with_non_allowlisted_identifier() {
        let declaration = declaration_for("MIT AND GPL-2.0-only");
        assert!(declaration.syntax_valid);
        assert!(declaration.identifiers_valid);
        assert_eq!(
            declaration.policy_verdict,
            LicensePolicyVerdict::ReviewRequired
        );
        assert_eq!(declaration.policy_reasons, ["not_in_allowlist"]);
    }

    #[test]
    fn license_policy_allows_or_satisfiable_by_an_allowlisted_branch() {
        let declaration = declaration_for("GPL-2.0-only OR MIT");
        assert_eq!(declaration.policy_verdict, LicensePolicyVerdict::Allowed);
        assert!(declaration.identifiers_valid);
        assert_eq!(declaration.policy_reasons, ["not_in_allowlist"]);
    }

    #[test]
    fn license_policy_requires_review_when_or_branch_has_unknown_identifier() {
        let declaration = declaration_for("MIT OR FooBar-1.0");
        assert!(declaration.syntax_valid);
        assert!(!declaration.identifiers_valid);
        assert_eq!(
            declaration.policy_verdict,
            LicensePolicyVerdict::ReviewRequired
        );
        assert_eq!(declaration.policy_reasons, ["unknown_identifier"]);
    }

    #[test]
    fn license_policy_requires_review_for_mpl() {
        let declaration = declaration_for("MPL-2.0");
        assert_eq!(
            declaration.policy_verdict,
            LicensePolicyVerdict::ReviewRequired
        );
        assert_eq!(declaration.policy_reasons, ["not_in_allowlist"]);
    }

    #[test]
    fn license_policy_requires_review_for_unknown_noassertion_and_licenseref() {
        for expression in [
            "FooBar-1.0",
            "NOASSERTION",
            "LicenseRef-Proprietary",
            "DocumentRef-example:LicenseRef-foo",
        ] {
            let declaration = declaration_for(expression);
            assert!(declaration.syntax_valid, "{expression}");
            assert!(!declaration.identifiers_valid, "{expression}");
            assert_eq!(
                declaration.policy_verdict,
                LicensePolicyVerdict::ReviewRequired,
                "{expression}"
            );
            assert_eq!(
                declaration.policy_reasons,
                ["unknown_identifier"],
                "{expression}"
            );
        }
    }

    #[test]
    fn license_policy_requires_review_for_deprecated_identifier() {
        let declaration = declaration_for("GPL-1.0");
        assert!(declaration.syntax_valid);
        assert!(!declaration.identifiers_valid);
        assert_eq!(
            declaration.policy_verdict,
            LicensePolicyVerdict::ReviewRequired
        );
        assert_eq!(declaration.policy_reasons, ["deprecated_identifier"]);
    }

    #[test]
    fn license_policy_with_exception_requires_known_exception() {
        let declaration = declaration_for("MIT WITH Classpath-exception-2.0");
        assert_eq!(declaration.policy_verdict, LicensePolicyVerdict::Allowed);
        assert!(declaration.identifiers_valid);
        assert!(declaration.policy_reasons.is_empty());

        let declaration = declaration_for("MIT WITH NoSuchException-1.0");
        assert_eq!(
            declaration.policy_verdict,
            LicensePolicyVerdict::ReviewRequired
        );
        assert!(!declaration.identifiers_valid);
        assert_eq!(declaration.policy_reasons, ["unknown_exception"]);
    }

    #[test]
    fn license_policy_records_or_later_suffix_as_diagnostic() {
        let declaration = declaration_for("MIT+");
        assert!(declaration.syntax_valid);
        assert!(declaration.identifiers_valid);
        assert_eq!(declaration.policy_verdict, LicensePolicyVerdict::Allowed);
        assert_eq!(declaration.policy_reasons, ["or_later_suffix_present"]);
    }

    #[test]
    fn license_policy_syntax_invalid_stays_syntax_invalid_and_review_required() {
        let declaration = declaration_for("MIT OR");
        assert!(!declaration.syntax_valid);
        assert!(!declaration.identifiers_valid);
        assert_eq!(
            declaration.policy_verdict,
            LicensePolicyVerdict::ReviewRequired
        );
        assert_eq!(declaration.policy_reasons, ["syntax_invalid"]);
    }

    #[test]
    fn license_policy_rejects_excessively_nested_parens_without_crashing() {
        let expression = format!("{}MIT{}", "(".repeat(10_000), ")".repeat(10_000));
        assert!(!is_spdx_expression_syntactically_valid(&expression));
        let declaration = declaration_for(&expression);
        assert!(!declaration.syntax_valid);
        assert!(!declaration.identifiers_valid);
        assert_eq!(
            declaration.policy_verdict,
            LicensePolicyVerdict::ReviewRequired
        );
        assert_eq!(declaration.policy_reasons, ["syntax_invalid"]);
    }

    #[test]
    fn syntax_and_policy_parsers_agree_on_corpus() {
        let deep = format!("{}MIT{}", "(".repeat(10_000), ")".repeat(10_000));
        let corpus: Vec<&str> = vec![
            "MIT OR Apache-2.0",
            "MIT AND (BSD-2-Clause OR Apache-2.0)",
            "GPL-3.0-only WITH Classpath-exception-2.0",
            "MIT OR FooBar-1.0",
            "MIT+",
            "NOASSERTION",
            "MIT OR",
            "MIT && Apache-2.0",
            "(MIT",
            "",
            &deep,
        ];
        for expression in corpus {
            assert_eq!(
                is_spdx_expression_syntactically_valid(expression),
                evaluate_spdx_policy(expression).is_some(),
                "{expression}"
            );
        }
    }

    #[test]
    fn license_declaration_deserializes_missing_policy_fields_fail_closed() {
        let declaration: LicenseDeclaration = serde_json::from_str(
            r#"{"ecosystem":"cargo","package_name":null,"expression":"MIT","source_manifest":"Cargo.toml","syntax_valid":true}"#,
        )
        .unwrap();
        assert!(!declaration.identifiers_valid);
        assert_eq!(
            declaration.policy_verdict,
            LicensePolicyVerdict::ReviewRequired
        );
        assert_eq!(declaration.policy_version, 0);
        assert!(declaration.policy_reasons.is_empty());
    }

    #[test]
    fn parses_pep508_names_and_constraints() {
        let (name, constraint) =
            parse_pep508_name("requests>=2.31; python_version >= '3.10'").unwrap();
        assert_eq!(name, "requests");
        assert!(constraint.starts_with(">="));
    }

    #[test]
    fn recognizes_supported_manifest_files() {
        assert!(is_package_manifest("Cargo.toml"));
        assert!(is_package_manifest("package.json"));
        assert!(is_package_manifest("pyproject.toml"));
        assert!(is_package_manifest("requirements.txt"));
        assert!(is_package_manifest("go.mod"));
        assert!(!is_package_manifest("Cargo.lock"));
    }

    #[test]
    fn cargo_lock_closure_separates_direct_transitive_and_unreachable() {
        let lock = "\
version = 4
[[package]]
name = \"root\"
version = \"0.1.0\"
dependencies = [\"direct 1.0.0\", \"missing 9.9.9\"]
[[package]]
name = \"direct\"
version = \"1.0.0\"
source = \"registry+https://github.com/rust-lang/crates.io-index\"
dependencies = [\"transitive 2.0.0\", \"dup 1.0.0\"]
[[package]]
name = \"transitive\"
version = \"2.0.0\"
source = \"registry+https://github.com/rust-lang/crates.io-index\"
[[package]]
name = \"dup\"
version = \"1.0.0\"
source = \"registry+https://github.com/rust-lang/crates.io-index\"
[[package]]
name = \"dup\"
version = \"2.0.0\"
source = \"registry+https://github.com/rust-lang/crates.io-index\"
[[package]]
name = \"stray\"
version = \"3.0.0\"
source = \"registry+https://github.com/rust-lang/crates.io-index\"
dependencies = [\"dup 2.0.0\"]
";
        let report = analyze_cargo_lock(lock).unwrap();
        assert_eq!(report.roots, ["root 0.1.0"]);
        assert_eq!(report.direct_dependencies, ["direct 1.0.0"]);
        assert_eq!(
            report.transitive_dependencies,
            ["dup 1.0.0", "transitive 2.0.0"]
        );
        assert_eq!(report.unreachable_packages, ["dup 2.0.0", "stray 3.0.0"]);
        assert_eq!(report.duplicate_names["dup"], ["1.0.0", "2.0.0"]);
        assert_eq!(
            report.unresolved_references,
            ["root 0.1.0 -> missing 9.9.9"]
        );
        assert_eq!(report.packages.len(), 6);
    }

    #[test]
    fn cargo_lock_closure_rejects_malformed_and_oversized_input() {
        assert!(analyze_cargo_lock("not toml [[[").is_err());
        assert!(analyze_cargo_lock("version = 4\n").is_err());
        assert!(analyze_cargo_lock(&"x = 1 #".repeat(300_000)).is_err());
    }
}

#[test]
fn inventories_dependencies_across_supported_package_manifests() {
    let root = std::env::temp_dir().join(format!("composer-dependencies-{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&root).unwrap();
    fs::write(
            root.join("Cargo.toml"),
            "[package]\nname = \"cargo-fixture\"\nversion = \"0.1.0\"\nlicense = \"MIT OR Apache-2.0\"\n[dependencies]\nserde = \"1\"\n[dev-dependencies]\ntempfile = \"3\"\n",
        )
        .unwrap();
    fs::write(
            root.join("package.json"),
            "{\"name\":\"web-fixture\",\"license\":\"MIT\",\"dependencies\":{\"express\":\"^4.0\"},\"devDependencies\":{\"vitest\":\"^2.0\"}}",
        )
        .unwrap();
    fs::write(
            root.join("pyproject.toml"),
            "[project]\nname = \"python-fixture\"\nlicense = \"BSD-3-Clause\"\ndependencies = [\"fastapi>=0.110\", \"pydantic[extra]>=2\"]\n[project.optional-dependencies]\ntest = [\"pytest>=8\"]\n",
        )
        .unwrap();
    fs::write(root.join("requirements.txt"), "requests==2.32\n").unwrap();
    fs::write(
            root.join("go.mod"),
            "module example.com/fixture\ngo 1.22\nrequire (\n github.com/example/lib v1.2.3\n github.com/example/testkit v0.4.0 // indirect\n)\n",
        )
        .unwrap();

    let paths = vec![
        PathBuf::from("Cargo.toml"),
        PathBuf::from("package.json"),
        PathBuf::from("pyproject.toml"),
        PathBuf::from("requirements.txt"),
        PathBuf::from("go.mod"),
    ];
    let inventory = inventory_manifests(&root, &paths).unwrap();

    assert!(
        inventory
            .dependencies
            .iter()
            .any(|item| { item.ecosystem == DependencyEcosystem::Cargo && item.name == "serde" })
    );
    assert!(
        inventory
            .dependencies
            .iter()
            .any(|item| { item.ecosystem == DependencyEcosystem::Npm && item.name == "express" })
    );
    assert!(
        inventory.dependencies.iter().any(|item| {
            item.ecosystem == DependencyEcosystem::Python && item.name == "fastapi"
        })
    );
    assert!(
        inventory
            .dependencies
            .iter()
            .any(|item| { item.ecosystem == DependencyEcosystem::Python && item.name == "pytest" })
    );
    assert!(inventory.dependencies.iter().any(|item| {
        item.ecosystem == DependencyEcosystem::Go && item.name == "github.com/example/lib"
    }));
    assert!(
        inventory
            .license_declarations
            .iter()
            .any(|item| { item.expression == "MIT OR Apache-2.0" && item.syntax_valid })
    );
    assert!(
        inventory
            .license_declarations
            .iter()
            .any(|item| { item.expression == "BSD-3-Clause" && item.syntax_valid })
    );

    let _ = fs::remove_dir_all(root);
}
