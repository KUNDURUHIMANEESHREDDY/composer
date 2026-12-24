// P0 #4: Executable feature capsule schema and generation

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

/// 4-dimensional semantic profile from P0 #1 semantic_rank engine
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SemanticProfile {
    /// Data-flow centrality: def-use chain depth, parameter binding, return surface,
    /// global reads/writes impact. Weight: 0.35 in final score.
    pub data_flow: DataFlowProfile,
    /// Effect surface: external effects, non-local returns, configuration dependence,
    /// purity, async execution. Weight: 0.30.
    pub effect_surface: EffectSurfaceProfile,
    /// Usage pattern: entry point, helper, library API, internal utility, testing hook.
    /// Weight: 0.20.
    pub usage_pattern: UsagePatternProfile,
    /// Capability relevance / taxonomy match. Generalized across repos, NOT hardcoded
    /// per repository. Weight: 0.15.
    pub taxonomy: TaxonomyProfile,
}

/// Data-flow profiling dimensions.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DataFlowProfile {
    /// def-use chain depth normalized to 0.0-1.0
    pub def_use_chain_depth: f64,
    /// Parameter binding breadth normalized to 0.0-1.0
    pub parameter_binding_breadth: f64,
    /// Return surface complexity normalized to 0.0-1.0
    pub return_surface: f64,
    /// Comma-separated list of global symbol names read
    pub global_reads: String,
    /// Comma-separated list of global symbol names written
    pub global_writes: String,
}

/// Effect surface profiling dimensions.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EffectSurfaceProfile {
    /// true if the symbol involves I/O, filesystem, network, process execution
    pub possible_external_effect: bool,
    /// true if the symbol returns via callback, promise, event emitter
    pub possible_non_local_return: bool,
    /// true if behavior changes based on configuration parameter
    pub configuration_dependent: bool,
    /// true if the symbol has no side effects, is deterministic
    pub pure_computation: bool,
    /// true if the symbol uses promises, async/await, callbacks
    pub async_execution: bool,
}

/// Usage pattern profiling dimensions.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UsagePatternProfile {
    /// true if the function is invoked by framework/cli to start process
    pub entry_point: bool,
    /// true if the function is a supporting function called by entry points
    pub helper: bool,
    /// true if the symbol is part of the public API surface for consumers
    pub library_api: bool,
    /// true if the symbol is used within the codebase only, not public API
    pub internal_utility: bool,
    /// true if the symbol is exposed for test purposes
    pub testing_hook: bool,
}

/// Taxonomy / feature category profiling — generalized across repos, NOT hardcoded per repo.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TaxonomyProfile {
    /// Generalized feature category: "format", "render", "resolve", "validate", etc.
    /// Pattern-matched on symbol name characteristics and kind, not repository-specific.
    pub feature_category: String,
    /// Confidence 0.0-1.0: how well the symbol matches the category
    pub confidence: f64,
}

/// A test case within the capsule's test harness.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TestCase {
    /// Unique test case identifier
    pub id: String,
    /// Input parameters for the test (serialized)
    pub input: String,
    /// Expected output from the core symbol
    pub expected_output: String,
    /// Pre-condition (what must be true before test runs)
    pub pre_condition: String,
    /// Post-condition (what must be true after test runs)
    pub post_condition: String,
    /// Whether the test passed
    pub passed: bool,
    /// Error message if test failed
    pub error: Option<String>,
}

/// Behavioral specification for the capsule's core symbol.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BehavioralSpecification {
    /// Pre-conditions: what must hold before the symbol is called
    pub pre_conditions: Vec<String>,
    /// Post-conditions: what is guaranteed after the symbol runs
    pub post_conditions: Vec<String>,
    /// Side effects: I/O, state changes, external interactions
    pub side_effects: Vec<String>,
    /// Purity indicator: true if the computation is deterministic/impact-free
    pub is_pure: bool,
    /// Required inputs/runtime dependencies
    pub required_runtime: Vec<String>,
}

/// A transitive dependency with its rationale, prioritized by semantic_rank score.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TransitiveDependency {
    /// Symbol ID
    pub symbol_id: String,
    /// Symbol name
    pub symbol_name: String,
    /// Symbol kind (Function, Method, etc.)
    pub kind: String,
    /// Source file path
    pub file_path: PathBuf,
    /// Semantic rank score (0.0-100.0) prioritizing critical dependencies
    pub semantic_rank_score: f64,
    /// Rationale for including this dependency
    pub rationale: String,
    /// Whether this is a direct or transitive dependency
    pub depth: usize,
}

/// The core symbol included in the capsule with its full source.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CoreSymbol {
    /// Symbol ID
    pub symbol_id: String,
    /// Symbol name
    pub symbol_name: String,
    /// Symbol kind
    pub kind: String,
    /// Source file path
    pub file_path: PathBuf,
    /// Full source code
    pub source_code: String,
    /// Semantic rank profile
    pub semantic_profile: SemanticProfile,
    /// Rank score
    pub rank_score: f64,
}

/// Complete executable capsule JSON schema for P0 #4.
///
/// This capsule can be compiled with `cargo check` in isolation and its core
/// functionality can be executed to produce expected output.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExecutableCapsule {
    /// Unique capsule identifier
    pub capsule_id: String,
    /// Capability ID this capsule realizes
    pub capability_id: String,
    /// Human-readable description
    pub description: String,
    /// Schema version (for forward compatibility)
    pub schema_version: u32,
    /// The core symbol that is the entry point of the capsule
    pub core_symbol: CoreSymbol,
    /// All transitive dependencies prioritized by semantic_rank scores.
    /// Includes rationale for why each dependency is needed.
    pub transitive_dependencies: Vec<TransitiveDependency>,
    /// Test harness with at least 3 test cases covering core functionality
    pub test_harness: TestHarness,
    /// Behavioral specification (pre/post conditions, side effects)
    pub behavioral_specification: BehavioralSpecification,
    /// The import graph used for dependency closure, for reproducibility
    pub import_graph_signature: String,
    /// Semantic ranking summary used for dependency prioritization
    pub semantic_ranking_summary: String,
}

/// Test harness containing multiple test cases for capsule validation.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TestHarness {
    /// Unique test harness identifier
    pub harness_id: String,
    /// List of test cases (minimum 3)
    pub test_cases: Vec<TestCase>,
    /// Whether all tests pass
    pub all_passed: bool,
}

/// Status of a single test case execution.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TestStatus {
    /// Test executed and output matched expected output with all conditions holding.
    Pass,
    /// Test executed but output diverged or a condition failed.
    Fail,
    /// Test could not be executed (missing source, unresolved dependency, runtime error).
    Error,
    /// Test exceeded its per-test-case timeout and was killed.
    Timeout,
}

/// Result of executing a single test case inside a sandboxed environment.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TestResult {
    /// Unique test case identifier
    pub test_id: String,
    /// Execution status
    pub status: TestStatus,
    /// Actual output produced by the test (stdout, normalized)
    pub actual_output: String,
    /// Expected output from the test case definition
    pub expected_output: String,
    /// Captured evidence: stdout, stderr, exit code, duration
    pub evidence: TestEvidence,
    /// Wall-clock duration in milliseconds
    pub duration_ms: u64,
}

/// Captured evidence from a test case execution.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TestEvidence {
    /// Standard output captured during execution
    pub stdout: String,
    /// Standard error captured during execution
    pub stderr: String,
    /// Process exit code (None if killed by timeout)
    pub exit_code: Option<i32>,
    /// Whether the process was killed by timeout
    pub killed_by_timeout: bool,
}

/// Language runtime supported for test execution inside the sandbox.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LanguageRuntime {
    /// Rust: cargo test
    Rust,
    /// JavaScript/TypeScript: node test or vitest
    JavaScript,
    /// Python: pytest
    Python,
}

/// Description of the sandboxed execution environment (P1 #1).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SandboxEnv {
    /// Container image reference (pinned digest)
    pub image: String,
    /// Working directory inside the container where the capsule is mounted
    pub workspace_dir: String,
    /// Scratch directory for build artifacts (tmpfs)
    pub scratch_dir: String,
    /// Per-test-case timeout in seconds
    pub test_timeout_seconds: u64,
    /// Overall test harness timeout in seconds
    pub harness_timeout_seconds: u64,
    /// Whether network access is permitted inside the container
    pub network_allowed: bool,
    /// Memory limit in MiB
    pub memory_limit_mib: u64,
}

/// Observation of a side effect during test execution.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SideEffectObservation {
    /// Type of side effect observed
    pub effect_type: String,
    /// Description of what was observed
    pub description: String,
    /// File path involved (if filesystem effect)
    pub file_path: Option<String>,
    /// Timestamp of observation
    pub timestamp: String,
}

/// Aggregated verification report for all test cases in a capsule.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VerificationReport {
    /// Unique report identifier
    pub report_id: String,
    /// Capsule ID that was verified
    pub capsule_id: String,
    /// Per-test-case results
    pub test_results: Vec<TestResult>,
    /// Number of tests passed
    pub passed_count: usize,
    /// Number of tests failed
    pub failed_count: usize,
    /// Number of tests errored
    pub error_count: usize,
    /// Number of tests timed out
    pub timeout_count: usize,
    /// Total duration in milliseconds
    pub total_duration_ms: u64,
    /// Whether all test cases passed
    pub all_passed: bool,
    /// Human-readable verification summary
    pub summary: String,
    /// Side effects observed across all test executions
    pub side_effects: Vec<SideEffectObservation>,
}
