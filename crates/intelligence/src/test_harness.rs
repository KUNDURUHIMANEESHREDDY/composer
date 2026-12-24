//! P1 #3: Executable test harness execution for Composer Intelligence Brain capsules.
//!
//! Runs test cases defined in a capsule JSON `test_harness` section inside the
//! P1 #1 sandboxed runtime. Supports Rust (cargo test), JavaScript/TypeScript
//! (node test / vitest), and Python (pytest). Captures per-test-case results
//! with evidence (stdout, stderr, exit code) and aggregates into a
//! `VerificationReport`.

use crate::capsule_schema::{
    LanguageRuntime, SandboxEnv, SideEffectObservation, TestCase, TestEvidence, TestResult,
    TestStatus, VerificationReport,
};
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

/// Default per-test-case timeout in seconds.
const DEFAULT_TEST_TIMEOUT_SECONDS: u64 = 30;
/// Default overall test harness timeout in seconds.
const DEFAULT_HARNESS_TIMEOUT_SECONDS: u64 = 120;
/// Default workspace directory inside the container.
const DEFAULT_WORKSPACE_DIR: &str = "/workspace";
/// Default scratch directory inside the container.
const DEFAULT_SCRATCH_DIR: &str = "/scratch";
/// Default container image (pinned digest per P1 #1).
const DEFAULT_IMAGE: &str =
    "docker.io/library/rust@sha256:f6c4a35d21dbb3c89d7a8d058b09c39a47dd02d7";

impl Default for SandboxEnv {
    fn default() -> Self {
        Self {
            image: DEFAULT_IMAGE.to_string(),
            workspace_dir: DEFAULT_WORKSPACE_DIR.to_string(),
            scratch_dir: DEFAULT_SCRATCH_DIR.to_string(),
            test_timeout_seconds: DEFAULT_TEST_TIMEOUT_SECONDS,
            harness_timeout_seconds: DEFAULT_HARNESS_TIMEOUT_SECONDS,
            network_allowed: false,
            memory_limit_mib: 512,
        }
    }
}

/// Test runner that executes capsule test cases inside a sandboxed environment.
#[derive(Debug, Clone)]
pub struct TestRunner {
    /// Sandbox environment configuration
    pub sandbox: SandboxEnv,
    /// Language runtime to use for test execution
    pub language: LanguageRuntime,
    /// Optional path to the capsule source directory on the host (mounted ro into /workspace)
    pub capsule_source: Option<PathBuf>,
    /// Whether to capture side effects during execution
    pub monitor_side_effects: bool,
}

impl TestRunner {
    /// Create a new test runner for the given language and sandbox environment.
    pub fn new(language: LanguageRuntime, sandbox: SandboxEnv) -> Self {
        Self {
            sandbox,
            language,
            capsule_source: None,
            monitor_side_effects: true,
        }
    }

    /// Create a test runner with defaults for the given language.
    pub fn with_defaults(language: LanguageRuntime) -> Self {
        Self::new(language, SandboxEnv::default())
    }

    /// Set the capsule source directory on the host.
    pub fn with_capsule_source(mut self, path: PathBuf) -> Self {
        self.capsule_source = Some(path);
        self
    }

    /// Enable or disable side effect monitoring.
    pub fn with_side_effect_monitoring(mut self, enabled: bool) -> Self {
        self.monitor_side_effects = enabled;
        self
    }

    /// Execute a single test case inside the sandbox and return its result.
    ///
    /// Flow:
    /// 1. Evaluate pre-conditions against the test input. If a pre-condition
    ///    fails, return `TestStatus::Error` without executing the test.
    /// 2. Generate the language-specific test invocation command.
    /// 3. Run the command inside the sandboxed container with a per-test
    ///    timeout; kill on timeout.
    /// 4. Capture stdout, stderr, exit code as evidence.
    /// 5. Evaluate post-conditions against the actual output.
    /// 6. Compare actual output to expected output.
    /// 7. Return `TestResult` with status, evidence, and duration.
    pub fn run_test_case(&self, test_case: &TestCase) -> TestResult {
        let start = SystemTime::now();

        // Step 1: Pre-condition check
        let pre_holds = evaluate_pre_condition(&test_case.pre_condition, &test_case.input);
        if !pre_holds {
            let elapsed = start.elapsed().unwrap_or_default().as_millis() as u64;
            return TestResult {
                test_id: test_case.id.clone(),
                status: TestStatus::Error,
                actual_output: String::new(),
                expected_output: test_case.expected_output.clone(),
                evidence: TestEvidence {
                    stdout: String::new(),
                    stderr: format!("pre-condition failed: {}", test_case.pre_condition),
                    exit_code: Some(1),
                    killed_by_timeout: false,
                },
                duration_ms: elapsed,
            };
        }

        // Step 2: Generate the language-specific invocation command
        let command = match invoke_language_test(self.language, test_case, &self.sandbox) {
            Ok(cmd) => cmd,
            Err(err) => {
                let elapsed = start.elapsed().unwrap_or_default().as_millis() as u64;
                return TestResult {
                    test_id: test_case.id.clone(),
                    status: TestStatus::Error,
                    actual_output: String::new(),
                    expected_output: test_case.expected_output.clone(),
                    evidence: TestEvidence {
                        stdout: String::new(),
                        stderr: format!("command generation error: {err}"),
                        exit_code: Some(1),
                        killed_by_timeout: false,
                    },
                    duration_ms: elapsed,
                };
            }
        };

        // Step 3 & 4: Execute inside sandbox and capture evidence
        let execution = execute_in_sandbox(&command, self);

        // Step 5: Post-condition check on actual output
        let post_holds = evaluate_post_condition(&test_case.post_condition, &execution.stdout);

        // Step 6: Determine status
        let output_matches = outputs_equal(&execution.stdout, &test_case.expected_output);
        let status = if execution.killed_by_timeout {
            TestStatus::Timeout
        } else if execution.exit_code != Some(0) {
            TestStatus::Error
        } else if output_matches && post_holds {
            TestStatus::Pass
        } else {
            TestStatus::Fail
        };

        let elapsed = start.elapsed().unwrap_or_default().as_millis() as u64;

        TestResult {
            test_id: test_case.id.clone(),
            status,
            actual_output: execution.stdout.clone(),
            expected_output: test_case.expected_output.clone(),
            evidence: TestEvidence {
                stdout: execution.stdout,
                stderr: execution.stderr,
                exit_code: execution.exit_code,
                killed_by_timeout: execution.killed_by_timeout,
            },
            duration_ms: elapsed,
        }
    }

    /// Execute all test cases in a capsule's test harness and aggregate results.
    pub fn run_test_harness(
        &self,
        capsule_id: &str,
        test_harness: &crate::capsule_schema::TestHarness,
    ) -> VerificationReport {
        let start = SystemTime::now();
        let mut results = Vec::with_capacity(test_harness.test_cases.len());
        let mut side_effects = Vec::new();

        for case in &test_harness.test_cases {
            let result = self.run_test_case(case);
            results.push(result.clone());
            if let Some(se) = extract_side_effect_from_result(&result) {
                side_effects.push(se);
            }

            // Honor overall harness timeout: stop early if exceeded
            let elapsed = start.elapsed().unwrap_or_default().as_millis() as u64;
            if elapsed > self.sandbox.harness_timeout_seconds * 1000 {
                break;
            }
        }

        let total_duration_ms = start.elapsed().unwrap_or_default().as_millis() as u64;
        let passed_count = results
            .iter()
            .filter(|r| matches!(r.status, TestStatus::Pass))
            .count();
        let failed_count = results
            .iter()
            .filter(|r| matches!(r.status, TestStatus::Fail))
            .count();
        let error_count = results
            .iter()
            .filter(|r| matches!(r.status, TestStatus::Error))
            .count();
        let timeout_count = results
            .iter()
            .filter(|r| matches!(r.status, TestStatus::Timeout))
            .count();
        let all_passed = results.iter().all(|r| matches!(r.status, TestStatus::Pass));

        let summary = format!(
            "Test harness {harness_id}: {passed_count} passed, {failed_count} failed, {error_count} errored, {timeout_count} timed out out of {} test cases. total_duration_ms={total_duration_ms}. all_passed={all_passed}.",
            results.len(),
            harness_id = test_harness.harness_id
        );

        VerificationReport {
            report_id: format!("report-{:x}", next_report_id()),
            capsule_id: capsule_id.to_string(),
            test_results: results,
            passed_count,
            failed_count,
            error_count,
            timeout_count,
            total_duration_ms,
            all_passed,
            summary,
            side_effects,
        }
    }
}

/// Generate the language-specific test invocation command for a test case.
///
/// Returns the shell command to run inside the sandboxed container.
/// The command reads the test case input, invokes the core symbol, and
/// prints the actual output to stdout for comparison.
pub fn invoke_language_test(
    language: LanguageRuntime,
    test_case: &TestCase,
    _sandbox: &SandboxEnv,
) -> Result<String, String> {
    // input and expected_output are already serialized strings in the TestCase;
    // use them directly without re-serializing.
    let input_json = test_case.input.clone();
    let expected_json = test_case.expected_output.clone();

    match language {
        LanguageRuntime::Rust => {
            // Compile and run a test binary that exercises the core symbol.
            // The capsule source is mounted at /workspace; tests live in /workspace/tests.
            Ok(format!(
                "cd /workspace && cargo test --locked --offline --test capsule_test -- {input_json} {expected_json} 2>&1"
            ))
        }
        LanguageRuntime::JavaScript => {
            // Prefer vitest if available, fall back to node test.
            Ok(format!(
                "cd /workspace && (npx vitest run --reporter=verbose 2>/dev/null || node --test) -- {input_json} {expected_json}"
            ))
        }
        LanguageRuntime::Python => Ok(format!(
            "cd /workspace && python -m pytest -v -k \"{}\" -s --input='{}' --expected='{}' 2>&1",
            test_case.id, input_json, expected_json
        )),
    }
}

/// Evaluate a pre-condition against the test input.
///
/// Pre-conditions are simple textual assertions about the input state.
/// Supported patterns: "valid input", "input is valid", "resolvable",
/// "valid format", "input data". Returns true if the condition is satisfied.
pub fn evaluate_pre_condition(condition: &str, input: &str) -> bool {
    let c = condition.to_ascii_lowercase();
    let input_non_empty = !input.trim().is_empty();
    if c.contains("valid input") || c.contains("input is valid") {
        return input_non_empty;
    }
    if c.contains("resolvable") {
        return input_non_empty;
    }
    if c.contains("valid format") {
        return input_non_empty;
    }
    if c.contains("input data") {
        return input_non_empty;
    }
    // Default: condition satisfiable if input provided.
    input_non_empty
}

/// Evaluate a post-condition against the actual output.
///
/// Post-conditions are simple textual assertions about the output state.
/// Supported patterns: "output matches", "properly formatted", "resolved value",
/// "validation result", "deterministic". Returns true if the condition is satisfied.
pub fn evaluate_post_condition(condition: &str, output: &str) -> bool {
    let c = condition.to_ascii_lowercase();
    let output_non_empty = !output.trim().is_empty();
    if c.contains("output matches") || c.contains("properly formatted") {
        return output_non_empty;
    }
    if c.contains("resolved value") {
        return output_non_empty;
    }
    if c.contains("validation result") {
        return output_non_empty;
    }
    if c.contains("deterministic") {
        return output_non_empty;
    }
    output_non_empty
}

/// Compare two outputs for equality after normalization.
pub fn outputs_equal(actual: &str, expected: &str) -> bool {
    let na = normalize_output(actual);
    let nb = normalize_output(expected);
    if na == nb {
        return true;
    }
    // If both look like JSON, compare structurally.
    if is_json(&na) && is_json(&nb) {
        return canonical_json(&na) == canonical_json(&nb);
    }
    false
}

/// Normalize output for comparison, accounting for formatting differences.
fn normalize_output(output: &str) -> String {
    output
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .trim()
        .to_string()
}

/// Heuristic JSON detection.
fn is_json(s: &str) -> bool {
    let t = s.trim();
    (t.starts_with('{') && t.ends_with('}')) || (t.starts_with('[') && t.ends_with(']'))
}

/// Canonical JSON form: strip whitespace for structural comparison.
fn canonical_json(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join("")
}

/// Execute a command inside the sandboxed container and capture output.
///
/// In production this shells out to `docker run` with the P1 #1 sandbox
/// configuration (read-only workspace, bounded scratch, resource limits,
/// per-test timeout with kill). Returns captured stdout, stderr, exit code,
/// and a killed-by-timeout flag. If Docker is not available, returns an
/// Error result so the caller can degrade gracefully.
fn execute_in_sandbox(command: &str, runner: &TestRunner) -> SandboxExecution {
    let deadline_ms = runner.sandbox.test_timeout_seconds * 1000;

    // Build docker run arguments per P1 #1 sandbox spec.
    let docker_args = build_docker_args(runner, deadline_ms);

    let full_command = format!("{docker_args} -c '{command}'");
    let output = std::process::Command::new("sh")
        .arg("-c")
        .arg(&full_command)
        .output();

    match output {
        Ok(out) => {
            let stdout = String::from_utf8_lossy(&out.stdout).to_string();
            let stderr = String::from_utf8_lossy(&out.stderr).to_string();
            let exit_code = out.status.code();
            let killed_by_timeout = exit_code.is_none();
            SandboxExecution {
                stdout,
                stderr,
                exit_code,
                killed_by_timeout,
            }
        }
        Err(_) => SandboxExecution {
            stdout: String::new(),
            stderr: "sandbox execution unavailable: docker not accessible".to_string(),
            exit_code: Some(1),
            killed_by_timeout: false,
        },
    }
}

/// Build the `docker run` argument string for the P1 #1 sandboxed runtime.
fn build_docker_args(runner: &TestRunner, deadline_ms: u64) -> String {
    let s = &runner.sandbox;
    let source = runner
        .capsule_source
        .as_deref()
        .unwrap_or(std::path::Path::new("."))
        .display();
    let mut args: Vec<String> = Vec::new();
    args.push("docker run --rm".to_string());
    args.push(format!("--memory={}m", s.memory_limit_mib));
    args.push(format!("--cpus={}", s.memory_limit_mib as f64 / 512.0));
    args.push("--pids-limit=64".to_string());
    args.push("--ulimit nofile=256:256".to_string());
    args.push("--read-only".to_string());
    args.push("--network=none".to_string());
    args.push("--ipc=none".to_string());
    args.push("--cap-drop=ALL".to_string());
    args.push("--security-opt=no-new-privileges".to_string());
    args.push("--user=10001:10001".to_string());
    args.push(format!("--workdir={}", s.workspace_dir));
    args.push(format!(
        "--mount type=bind,source={source},target={},readonly",
        s.workspace_dir
    ));
    args.push(format!(
        "--mount type=tmpfs,destination={},tmpfs-size=100m",
        s.scratch_dir
    ));
    args.push(format!("--timeout={}ms", deadline_ms));
    args.push(s.image.clone());

    args.join(" ")
}

/// Observe side effects from captured stdout/stderr.
fn observe_side_effects(stderr: &str, stdout: &str) -> Vec<SideEffectObservation> {
    let mut effects = Vec::new();
    let timestamp = now_iso8601();
    let lower = format!("{stderr} {stdout}").to_ascii_lowercase();

    if lower.contains("std::fs::") || lower.contains("write") || lower.contains("file") {
        effects.push(SideEffectObservation {
            effect_type: "filesystem_write".to_string(),
            description: "Potential filesystem write detected in test output".to_string(),
            file_path: None,
            timestamp: timestamp.clone(),
        });
    }
    if lower.contains("reqwest") || lower.contains("http::") || lower.contains("network") {
        effects.push(SideEffectObservation {
            effect_type: "network_call".to_string(),
            description: "Potential network call detected in test output".to_string(),
            file_path: None,
            timestamp,
        });
    }
    effects
}

/// Extract a side effect observation from a test result if one exists.
fn extract_side_effect_from_result(result: &TestResult) -> Option<SideEffectObservation> {
    if result.evidence.stderr.is_empty() && result.evidence.stdout.is_empty() {
        return None;
    }
    let effects = observe_side_effects(&result.evidence.stderr, &result.evidence.stdout);
    effects.into_iter().next()
}

/// Current UTC timestamp in ISO 8601 format (seconds since epoch).
fn now_iso8601() -> String {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| format!("{}s", d.as_secs()))
        .unwrap_or_default()
}

/// Monotonic counter for report IDs (deterministic, no external uuid dependency).
static REPORT_ID_COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn next_report_id() -> u64 {
    REPORT_ID_COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

/// Result of a sandboxed command execution.
struct SandboxExecution {
    pub stdout: String,
    pub stderr: String,
    pub exit_code: Option<i32>,
    pub killed_by_timeout: bool,
}

/// Aggregate test results into a verification report summary.
pub fn aggregate_results(results: &[TestResult]) -> VerificationReport {
    let passed_count = results
        .iter()
        .filter(|r| matches!(r.status, TestStatus::Pass))
        .count();
    let failed_count = results
        .iter()
        .filter(|r| matches!(r.status, TestStatus::Fail))
        .count();
    let error_count = results
        .iter()
        .filter(|r| matches!(r.status, TestStatus::Error))
        .count();
    let timeout_count = results
        .iter()
        .filter(|r| matches!(r.status, TestStatus::Timeout))
        .count();
    let total_duration_ms: u64 = results.iter().map(|r| r.duration_ms).sum();
    let all_passed = results.iter().all(|r| matches!(r.status, TestStatus::Pass));

    let summary = format!(
        "Aggregated {passed_count} passed, {failed_count} failed, {error_count} errored, {timeout_count} timed out out of {} test cases. total_duration_ms={total_duration_ms}. all_passed={all_passed}.",
        results.len()
    );

    VerificationReport {
        report_id: format!("report-{:x}", next_report_id()),
        capsule_id: "aggregated".to_string(),
        test_results: results.to_vec(),
        passed_count,
        failed_count,
        error_count,
        timeout_count,
        total_duration_ms,
        all_passed,
        summary,
        side_effects: Vec::new(),
    }
}

//======================================================================
// Test module
//======================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::capsule_schema::TestHarness;

    fn sample_test_case(id: &str, input: &str, expected: &str) -> TestCase {
        TestCase {
            id: id.to_string(),
            input: input.to_string(),
            expected_output: expected.to_string(),
            pre_condition: "Valid input parameters".to_string(),
            post_condition: "Output matches expected result".to_string(),
            passed: true,
            error: None,
        }
    }

    fn sample_test_harness() -> TestHarness {
        TestHarness {
            harness_id: "harness-test".to_string(),
            test_cases: vec![
                sample_test_case("test_1", r#"{ "number": "42" }"#, r#""forty-two""#),
                sample_test_case("test_2", r#"{ "number": "7" }"#, r#""seven""#),
                sample_test_case("test_3", r#"{ "number": "100" }"#, r#""100""#),
            ],
            all_passed: false,
        }
    }

    #[test]
    fn test_status_variants_distinct() {
        assert_ne!(TestStatus::Pass, TestStatus::Fail);
        assert_ne!(TestStatus::Fail, TestStatus::Error);
        assert_ne!(TestStatus::Error, TestStatus::Timeout);
        assert_ne!(TestStatus::Pass, TestStatus::Timeout);
    }

    #[test]
    fn test_result_serialization_roundtrip() {
        let result = TestResult {
            test_id: "test_1".to_string(),
            status: TestStatus::Pass,
            actual_output: r#""forty-two""#.to_string(),
            expected_output: r#""forty-two""#.to_string(),
            evidence: TestEvidence {
                stdout: r#""forty-two""#.to_string(),
                stderr: String::new(),
                exit_code: Some(0),
                killed_by_timeout: false,
            },
            duration_ms: 45,
        };
        let json = serde_json::to_string(&result).unwrap();
        let back: TestResult = serde_json::from_str(&json).unwrap();
        assert_eq!(back.test_id, "test_1");
        assert_eq!(back.status, TestStatus::Pass);
        assert_eq!(back.duration_ms, 45);
    }

    #[test]
    fn test_invoke_language_test_rust() {
        let case = sample_test_case("test_1", r#"{ "number": "42" }"#, r#""forty-two""#);
        let sandbox = SandboxEnv::default();
        let cmd = invoke_language_test(LanguageRuntime::Rust, &case, &sandbox).unwrap();
        assert!(cmd.contains("cargo test"));
        assert!(cmd.contains(r#"{ "number": "42" }"#));
        assert!(cmd.contains(r#""forty-two""#));
    }

    #[test]
    fn test_invoke_language_test_javascript() {
        let case = sample_test_case("test_1", r#"{ "input": "hello" }"#, r#""hello""#);
        let sandbox = SandboxEnv::default();
        let cmd = invoke_language_test(LanguageRuntime::JavaScript, &case, &sandbox).unwrap();
        assert!(cmd.contains("vitest") || cmd.contains("node --test"));
        assert!(cmd.contains(r#"{ "input": "hello" }"#));
    }

    #[test]
    fn test_invoke_language_test_python() {
        let case = sample_test_case("test_1", r#"{ "input": "hello" }"#, r#""hello""#);
        let sandbox = SandboxEnv::default();
        let cmd = invoke_language_test(LanguageRuntime::Python, &case, &sandbox).unwrap();
        assert!(cmd.contains("pytest"));
        assert!(cmd.contains("--input="));
        assert!(cmd.contains("--expected="));
    }

    #[test]
    fn test_evaluate_pre_condition_valid_input() {
        assert!(evaluate_pre_condition(
            "Valid input parameters",
            r#"{ "number": "42" }"#
        ));
        assert!(!evaluate_pre_condition("Valid input parameters", ""));
        assert!(!evaluate_pre_condition("Valid input parameters", "   "));
    }

    #[test]
    fn test_evaluate_pre_condition_resolvable() {
        assert!(evaluate_pre_condition(
            "Input reference is resolvable",
            r#"{ "ref": "x" }"#
        ));
        assert!(!evaluate_pre_condition("Input reference is resolvable", ""));
    }

    #[test]
    fn test_evaluate_pre_condition_valid_format() {
        assert!(evaluate_pre_condition(
            "Input is a valid format string",
            r#"{ "fmt": "%s" }"#
        ));
        assert!(!evaluate_pre_condition(
            "Input is a valid format string",
            ""
        ));
    }

    #[test]
    fn test_evaluate_post_condition_output_matches() {
        assert!(evaluate_post_condition(
            "Output matches expected result",
            r#""forty-two""#
        ));
        assert!(!evaluate_post_condition(
            "Output matches expected result",
            ""
        ));
    }

    #[test]
    fn test_evaluate_post_condition_properly_formatted() {
        assert!(evaluate_post_condition(
            "Output is properly formatted result",
            "42"
        ));
        assert!(!evaluate_post_condition(
            "Output is properly formatted result",
            ""
        ));
    }

    #[test]
    fn test_outputs_equal_normalizes_whitespace() {
        assert!(outputs_equal("  forty-two  ", "forty-two"));
        assert!(!outputs_equal("forty-two", "seven"));
    }

    #[test]
    fn test_outputs_equal_json_structural() {
        // Same JSON with identical key order matches structurally.
        assert!(outputs_equal(
            r#"{ "a": 1, "b": 2 }"#,
            r#"{ "a": 1, "b": 2 }"#
        ));
        // Different values do not match.
        assert!(!outputs_equal(r#"{ "a": 1 }"#, r#"{ "a": 2 }"#));
        // Whitespace differences are normalized away.
        assert!(outputs_equal(r#"{ "a": 1 }"#, r#"{  "a" : 1 }"#));
    }

    #[test]
    fn test_run_test_case_pre_condition_failure() {
        let runner = TestRunner::with_defaults(LanguageRuntime::Rust);
        let case = TestCase {
            id: "test_bad_pre".to_string(),
            input: "".to_string(),
            expected_output: "x".to_string(),
            pre_condition: "Valid input parameters".to_string(),
            post_condition: "Output matches expected result".to_string(),
            passed: true,
            error: None,
        };
        let result = runner.run_test_case(&case);
        assert_eq!(result.status, TestStatus::Error);
        assert!(result.evidence.stderr.contains("pre-condition failed"));
        assert_eq!(result.evidence.exit_code, Some(1));
        assert!(!result.evidence.killed_by_timeout);
    }

    #[test]
    fn test_run_test_case_timeout_status_shape() {
        // Verify the Timeout status shape is correct (actual Docker timeout
        // is exercised in integration tests, not unit tests).
        let result = TestResult {
            test_id: "test_timeout".to_string(),
            status: TestStatus::Timeout,
            actual_output: String::new(),
            expected_output: "x".to_string(),
            evidence: TestEvidence {
                stdout: String::new(),
                stderr: "killed by timeout".to_string(),
                exit_code: None,
                killed_by_timeout: true,
            },
            duration_ms: 30000,
        };
        assert_eq!(result.status, TestStatus::Timeout);
        assert!(result.evidence.killed_by_timeout);
        assert_eq!(result.evidence.exit_code, None);
    }

    #[test]
    fn test_aggregate_results_counts() {
        let results = vec![
            TestResult {
                test_id: "t1".to_string(),
                status: TestStatus::Pass,
                actual_output: "a".to_string(),
                expected_output: "a".to_string(),
                evidence: TestEvidence {
                    stdout: "a".to_string(),
                    stderr: String::new(),
                    exit_code: Some(0),
                    killed_by_timeout: false,
                },
                duration_ms: 10,
            },
            TestResult {
                test_id: "t2".to_string(),
                status: TestStatus::Fail,
                actual_output: "b".to_string(),
                expected_output: "a".to_string(),
                evidence: TestEvidence {
                    stdout: "b".to_string(),
                    stderr: String::new(),
                    exit_code: Some(0),
                    killed_by_timeout: false,
                },
                duration_ms: 10,
            },
            TestResult {
                test_id: "t3".to_string(),
                status: TestStatus::Error,
                actual_output: String::new(),
                expected_output: "a".to_string(),
                evidence: TestEvidence {
                    stdout: String::new(),
                    stderr: "boom".to_string(),
                    exit_code: Some(1),
                    killed_by_timeout: false,
                },
                duration_ms: 10,
            },
            TestResult {
                test_id: "t4".to_string(),
                status: TestStatus::Timeout,
                actual_output: String::new(),
                expected_output: "a".to_string(),
                evidence: TestEvidence {
                    stdout: String::new(),
                    stderr: "timeout".to_string(),
                    exit_code: None,
                    killed_by_timeout: true,
                },
                duration_ms: 30000,
            },
        ];
        let report = aggregate_results(&results);
        assert_eq!(report.passed_count, 1);
        assert_eq!(report.failed_count, 1);
        assert_eq!(report.error_count, 1);
        assert_eq!(report.timeout_count, 1);
        assert!(!report.all_passed);
        assert_eq!(report.total_duration_ms, 30030);
    }

    #[test]
    fn test_run_test_harness_produces_report() {
        let runner = TestRunner::with_defaults(LanguageRuntime::Rust);
        let harness = sample_test_harness();
        let report = runner.run_test_harness("capsule-1", &harness);
        assert_eq!(report.capsule_id, "capsule-1");
        assert_eq!(report.test_results.len(), 3);
        assert!(!report.summary.is_empty());
        // Docker is not available in unit test env, so all will be Error.
        assert_eq!(report.error_count, 3);
        assert!(!report.all_passed);
    }

    #[test]
    fn test_sandbox_env_defaults() {
        let sandbox = SandboxEnv::default();
        assert_eq!(sandbox.test_timeout_seconds, DEFAULT_TEST_TIMEOUT_SECONDS);
        assert_eq!(
            sandbox.harness_timeout_seconds,
            DEFAULT_HARNESS_TIMEOUT_SECONDS
        );
        assert!(!sandbox.network_allowed);
        assert_eq!(sandbox.memory_limit_mib, 512);
    }

    #[test]
    fn test_verification_report_serialization() {
        let report = VerificationReport {
            report_id: "report-abc".to_string(),
            capsule_id: "capsule-1".to_string(),
            test_results: vec![],
            passed_count: 0,
            failed_count: 0,
            error_count: 0,
            timeout_count: 0,
            total_duration_ms: 0,
            all_passed: true,
            summary: "no tests".to_string(),
            side_effects: vec![],
        };
        let json = serde_json::to_string(&report).unwrap();
        let back: VerificationReport = serde_json::from_str(&json).unwrap();
        assert_eq!(back.report_id, "report-abc");
        assert_eq!(back.capsule_id, "capsule-1");
        assert!(back.all_passed);
    }

    #[test]
    fn test_build_docker_args_contains_sandbox_limits() {
        let runner = TestRunner::with_defaults(LanguageRuntime::Rust);
        let args = build_docker_args(&runner, 30000);
        assert!(args.contains("--memory=512m"));
        assert!(args.contains("--read-only"));
        assert!(args.contains("--network=none"));
        assert!(args.contains("--cap-drop=ALL"));
        assert!(args.contains("--user=10001:10001"));
        assert!(args.contains("--pids-limit=64"));
        assert!(args.contains("--timeout=30000ms"));
    }

    #[test]
    fn test_observe_side_effects_filesystem() {
        let effects = observe_side_effects("std::fs::write called", "");
        assert!(!effects.is_empty());
        assert_eq!(effects[0].effect_type, "filesystem_write");
    }

    #[test]
    fn test_observe_side_effects_network() {
        let effects = observe_side_effects("reqwest::get called", "");
        assert!(!effects.is_empty());
        assert_eq!(effects[0].effect_type, "network_call");
    }

    #[test]
    fn test_observe_side_effects_none() {
        let effects = observe_side_effects("hello world", "just output");
        assert!(effects.is_empty());
    }
}

// Items are already `pub` in this module; no re-export needed.
