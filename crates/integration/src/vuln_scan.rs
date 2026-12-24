//! Read-only vulnerability gating for resolved Cargo.lock files.
//!
//! Runs cargo-audit (operator-supplied via COMPOSER_CARGO_AUDIT) against a
//! resolved Cargo.lock and returns a VulnerabilityReport. The scan never
//! installs, selects, or authorizes any package; the report is decision
//! input only. When COMPOSER_CARGO_AUDIT is unset the scan is skipped and
//! existing verify-rust flows are unaffected.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::verified::VerifiedRustError;

const CARGO_AUDIT_ENV: &str = "COMPOSER_CARGO_AUDIT";

/// Additive vulnerability-scan evidence. Every field is defaulted so that
/// pre-existing BuildEvidence consumers keep working when the field is absent.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct VulnerabilityReport {
    #[serde(default)]
    pub schema_version: u32,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub cargo_audit_version: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub advisory_db_version: String,
    #[serde(default)]
    pub scan_skipped: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skip_reason: Option<String>,
    #[serde(default)]
    pub vulnerability_count: usize,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub findings: Vec<VulnerabilityFinding>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VulnerabilityFinding {
    pub id: String,
    pub package: String,
    pub version: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub severity: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub references: Vec<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub advisory: String,
}

/// Public entry point. Reads COMPOSER_CARGO_AUDIT; when unset the scan is
/// skipped. Delegates to run_scan so the logic can be exercised without
/// touching process environment variables.
pub fn scan_lockfile_vulnerabilities(
    lock_path: &Path,
) -> Result<VulnerabilityReport, VerifiedRustError> {
    let binary = std::env::var_os(CARGO_AUDIT_ENV).map(PathBuf::from);
    run_scan(lock_path, binary.as_deref())
}

/// Internal scan entry used by tests and by scan_lockfile_vulnerabilities.
/// `binary` is None when the operator has not opted in (scan skipped).
pub(crate) fn run_scan(
    lock_path: &Path,
    binary: Option<&Path>,
) -> Result<VulnerabilityReport, VerifiedRustError> {
    let binary = match binary {
        Some(b) => b.to_path_buf(),
        None => {
            return Ok(VulnerabilityReport {
                schema_version: 1,
                scan_skipped: true,
                skip_reason: Some(
                    "COMPOSER_CARGO_AUDIT is not configured; vulnerability scan skipped".into(),
                ),
                ..Default::default()
            });
        }
    };

    let version = tool_version(&binary)?;
    let output = run_audit(&binary, lock_path)?;
    let report = parse_audit_output(&output, &version)?;
    Ok(report)
}

fn tool_version(binary: &Path) -> Result<String, VerifiedRustError> {
    let output = std::process::Command::new(binary)
        .arg("--version")
        .output()
        .map_err(|e| {
            VerifiedRustError::Dependency(format!("cargo-audit binary is not executable: {e}"))
        })?;
    if !output.status.success() {
        return Err(VerifiedRustError::Dependency(
            "cargo-audit --version did not exit successfully".into(),
        ));
    }
    let text = String::from_utf8_lossy(&output.stdout);
    Ok(text.lines().next().unwrap_or("").trim().to_string())
}

fn run_audit(binary: &Path, lock_path: &Path) -> Result<String, VerifiedRustError> {
    let lock_dir = lock_path.parent().ok_or_else(|| {
        VerifiedRustError::Dependency("resolved Cargo.lock has no parent directory".into())
    })?;
    let output = std::process::Command::new(binary)
        .arg("--format")
        .arg("json")
        .arg("--file")
        .arg(lock_path)
        .current_dir(lock_dir)
        .env("CARGO_NET_OFFLINE", "1")
        .output()
        .map_err(|e| VerifiedRustError::Dependency(format!("failed to run cargo-audit: {e}")))?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    let trimmed = stdout.trim();
    if trimmed.is_empty() {
        return Err(VerifiedRustError::Dependency(
            "cargo-audit produced no output".into(),
        ));
    }
    Ok(trimmed.to_string())
}

fn parse_audit_output(
    output: &str,
    version: &str,
) -> Result<VulnerabilityReport, VerifiedRustError> {
    let parsed: Value = serde_json::from_str(output).map_err(|e| {
        VerifiedRustError::Dependency(format!("cargo-audit output is not valid JSON: {e}"))
    })?;

    let advisory_db_version = parsed
        .get("advisory_db")
        .and_then(|db| db.get("version"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();

    let vulnerabilities = parsed
        .get("vulnerabilities")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();

    let mut findings = Vec::new();
    for v in vulnerabilities {
        let package_obj = v.get("package").and_then(Value::as_object).cloned();
        let id = v
            .get("id")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string();
        let package = package_obj
            .as_ref()
            .and_then(|p| p.get("name").and_then(|n| n.as_str()))
            .unwrap_or("")
            .to_string();
        let pkg_version = package_obj
            .as_ref()
            .and_then(|p| p.get("version").and_then(|v| v.as_str()))
            .unwrap_or("")
            .to_string();
        let advisory = v.get("advisory").cloned().unwrap_or(Value::Null);
        let title = advisory
            .get("title")
            .and_then(|t| t.as_str())
            .unwrap_or("")
            .to_string();
        let severity = advisory
            .get("severity")
            .and_then(|s| s.as_str())
            .map(|s| s.to_string())
            .or_else(|| {
                advisory
                    .get("severity")
                    .and_then(|s| s.get("cvss_v3"))
                    .and_then(|v| v.as_str())
                    .map(|v| v.to_string())
            });
        let references: Vec<String> = advisory
            .get("references")
            .and_then(|r| r.as_array())
            .into_iter()
            .flatten()
            .filter_map(|r| r.get("url").and_then(|u| u.as_str()).map(|u| u.to_string()))
            .collect();
        let advisory_text = serde_json::to_string(&advisory).unwrap_or_default();

        findings.push(VulnerabilityFinding {
            id,
            package,
            version: pkg_version,
            title,
            severity,
            references,
            advisory: advisory_text,
        });
    }

    if !findings.is_empty() {
        let details: Vec<String> = findings
            .iter()
            .map(|f| format!("{} ({} {}): {}", f.id, f.package, f.version, f.title))
            .collect();
        return Err(VerifiedRustError::Dependency(format!(
            "cargo-audit found {} vulnerability(ies): {}",
            findings.len(),
            details.join("; ")
        )));
    }

    Ok(VulnerabilityReport {
        schema_version: 1,
        cargo_audit_version: version.to_string(),
        advisory_db_version,
        scan_skipped: false,
        skip_reason: None,
        vulnerability_count: 0,
        findings,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_lock() -> PathBuf {
        std::env::temp_dir().join(format!(
            "composer-vuln-test-{}.lock",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ))
    }

    fn write_mock_script(name: &str, body: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!("composer-vuln-mock-{name}.bat"));
        std::fs::write(&path, body).expect("write mock script");
        path
    }

    #[test]
    fn scan_skipped_when_cargo_audit_not_configured() {
        let report = run_scan(&temp_lock(), None).expect("skip should not error");
        assert!(report.scan_skipped);
        assert_eq!(report.vulnerability_count, 0);
        assert!(report.findings.is_empty());
        assert!(report.skip_reason.is_some());
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn scan_clean_lockfile_reports_zero_vulnerabilities() {
        let mock = write_mock_script(
            "clean",
            "@echo off\r\nif \"%~1\"==\"--version\" (echo cargo-audit 0.23.0 & exit /b)\r\necho {\r\necho   \"vulnerabilities\": []\r\necho }\r\n",
        );
        let report = run_scan(&temp_lock(), Some(&mock)).expect("clean scan should not error");
        assert!(!report.scan_skipped);
        assert_eq!(report.vulnerability_count, 0);
        assert!(report.findings.is_empty());
        assert!(!report.cargo_audit_version.is_empty());
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn scan_lockfile_with_vulnerability_returns_dependency_error() {
        let mock = write_mock_script(
            "vuln",
            "@echo off\r\nif \"%~1\"==\"--version\" (echo cargo-audit 0.23.0 & exit /b)\r\necho {\r\necho   \"vulnerabilities\": [\r\necho     {\r\necho       \"id\": \"RUSTSEC-TEST\",\r\necho       \"package\": { \"name\": \"demo\", \"version\": \"1.0.0\" },\r\necho       \"advisory\": { \"title\": \"test vulnerability\" }\r\necho     }\r\necho   ]\r\necho }\r\n",
        );
        let err = run_scan(&temp_lock(), Some(&mock)).expect_err("vulnerable scan should error");
        assert!(matches!(err, VerifiedRustError::Dependency(_)));
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn scan_unparseable_audit_output_returns_dependency_error() {
        let mock = write_mock_script(
            "garbage",
            "@echo off\r\nif \"%~1\"==\"--version\" (echo cargo-audit 0.23.0 & exit /b)\r\necho this is not json\r\n",
        );
        let err = run_scan(&temp_lock(), Some(&mock)).expect_err("garbage output should error");
        assert!(matches!(err, VerifiedRustError::Dependency(_)));
    }

    #[test]
    fn parse_audit_output_counts_zero_vulnerabilities() {
        let report = parse_audit_output(
            r#"{"version":"0.23.0","vulnerabilities":[]}"#,
            "cargo-audit 0.23.0",
        )
        .expect("empty vulnerabilities should parse");
        assert!(!report.scan_skipped);
        assert_eq!(report.vulnerability_count, 0);
        assert!(report.findings.is_empty());
    }

    #[test]
    fn parse_audit_output_rejects_unparseable_json() {
        let err = parse_audit_output("not json", "cargo-audit 0.23.0")
            .expect_err("invalid json should error");
        assert!(matches!(err, VerifiedRustError::Dependency(_)));
    }
}
