//! P1 #5: Self-correct failure → repair → re-verify loop for capsules.
//!
//! Autonomous self-correction for Composer Intelligence Brain capsules.
//! When test execution (P1 #3) or behavioral verification (P0 #5) fails, the
//! loop classifies the failure, diagnoses the root cause, applies a targeted
//! repair, re-verifies, and repeats up to `max_attempts` before escalating to
//! human review.
//!
//! Failure classification taxonomy:
//!   - CompilationError   : capsule will not compile (syntax / type error)
//!   - MissingDependency  : unresolved import / missing transitive dependency
//!   - BehavioralMismatch : extracted output diverges from original (P0 #5)
//!   - AssertionFailure   : compiled fine but test output != expected (P1 #4)
//!   - Timeout            : per-test or harness timeout exceeded (P1 #3)
//!   - SecurityViolation  : disallowed side effect observed in sandbox
use serde::{Deserialize, Serialize};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::behavioral_verification::BehavioralVerificationResult;
use crate::capsule_schema::{ExecutableCapsule, TransitiveDependency, VerificationReport};
use crate::model::Symbol;
use crate::test_harness::TestRunner;

/// Default maximum number of automated repair attempts before escalation.
const DEFAULT_MAX_ATTEMPTS: u32 = 3;
/// Minimum behavioral match score required to consider a capsule verified.
const DEFAULT_BEHAVIORAL_THRESHOLD: f64 = 0.95;

fn now_seconds() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or_default()
}

// =======================================================================
// Failure classification taxonomy
// =======================================================================

/// Source of a failure event.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FailureSource {
    TestExecution,
    BehavioralVerification,
    Compilation,
}

/// Categorized failure type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FailureType {
    /// Capsule source will not compile (syntax / type error).
    CompilationError,
    /// A transitive dependency is missing or an import is unresolved.
    MissingDependency,
    /// Extracted capsule output diverges from the original implementation.
    BehavioralMismatch,
    /// Capsule compiled but a test assertion failed (output != expected).
    AssertionFailure,
    /// A test case or the full harness exceeded its timeout.
    Timeout,
    /// A disallowed side effect (network / filesystem) was observed.
    SecurityViolation,
}

/// Classifies a failure event into a failure type.
pub struct FailureClassifier;

impl FailureClassifier {
    /// Classify a failure event based on its source and the available evidence.
    pub fn classify(event: &FailureEvent) -> FailureType {
        match event.source {
            FailureSource::Compilation => {
                if looks_like_missing_dependency(&event.error_message) {
                    FailureType::MissingDependency
                } else {
                    FailureType::CompilationError
                }
            }
            FailureSource::TestExecution => {
                if let Some(report) = &event.test_report {
                    if report.timeout_count > 0 {
                        return FailureType::Timeout;
                    }
                    if has_security_side_effects(report) {
                        return FailureType::SecurityViolation;
                    }
                    if report.error_count > 0 {
                        return FailureType::MissingDependency;
                    }
                    if report.failed_count > 0 {
                        return FailureType::AssertionFailure;
                    }
                }
                FailureType::AssertionFailure
            }
            FailureSource::BehavioralVerification => {
                if let Some(result) = &event.behavioral_result
                    && (!result.equivalence_check
                        || !result.side_effect_check
                        || result.behavioral_match_score < DEFAULT_BEHAVIORAL_THRESHOLD)
                {
                    return FailureType::BehavioralMismatch;
                }
                FailureType::BehavioralMismatch
            }
        }
    }
}

/// True if a compiler error mentions an unresolved import / missing module / crate.
fn looks_like_missing_dependency(message: &str) -> bool {
    let m = message.to_ascii_lowercase();
    m.contains("cannot find")
        || m.contains("unresolved import")
        || m.contains("module not found")
        || m.contains("no such file")
        || m.contains("unresolved name")
        || m.contains("missing dependency")
}

/// True if a test report reveals disallowed side effects.
fn has_security_side_effects(report: &VerificationReport) -> bool {
    report.side_effects.iter().any(|se| {
        let d = se.description.to_ascii_lowercase();
        d.contains("network") || d.contains("filesystem_write")
    })
}

// =======================================================================
// Failure event and diagnosis
// =======================================================================

/// A failure observation fed into the self-correction loop.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FailureEvent {
    /// Capsule that failed.
    pub capsule_id: String,
    /// Where the failure was observed.
    pub source: FailureSource,
    /// Compiler output / stderr / human-readable error.
    pub error_message: String,
    /// Test harness report when source is TestExecution.
    pub test_report: Option<VerificationReport>,
    /// Behavioral verification result when source is BehavioralVerification.
    pub behavioral_result: Option<BehavioralVerificationResult>,
    /// Seconds since epoch when the failure was observed.
    pub timestamp_seconds: u64,
}

/// Root-cause analysis of a failure.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Diagnosis {
    /// Classified failure type.
    pub failure_type: FailureType,
    /// Human-readable root cause.
    pub root_cause: String,
    /// Symbol implicated in the failure, if identifiable.
    pub affected_symbol: Option<String>,
    /// Confidence in the diagnosis (0.0-1.0).
    pub confidence: f64,
    /// Supporting evidence (compiler output, mismatched output, etc.).
    pub evidence: String,
}

/// Diagnoses the root cause of a failure event.
pub fn diagnose_failure(event: &FailureEvent) -> Diagnosis {
    let failure_type = FailureClassifier::classify(event);
    let (root_cause, affected_symbol, confidence, evidence) = match failure_type {
        FailureType::CompilationError => (
            "Capsule source contains a syntax or type error.".to_string(),
            None,
            0.8,
            event.error_message.clone(),
        ),
        FailureType::MissingDependency => (
            "A transitive dependency is missing from the capsule closure or ".to_string()
                + "an import could not be resolved.",
            None,
            0.85,
            event.error_message.clone(),
        ),
        FailureType::BehavioralMismatch => {
            let score = event
                .behavioral_result
                .as_ref()
                .map(|r| r.behavioral_match_score)
                .unwrap_or(0.0);
            (
                format!(
                    "Extracted capsule output diverges from the original \
                         implementation (behavioral match score {:.2}).",
                    score
                ),
                None,
                0.75,
                event
                    .behavioral_result
                    .as_ref()
                    .map(|r| r.verification_report.clone())
                    .unwrap_or_default(),
            )
        }
        FailureType::AssertionFailure => (
            "A compiled test case produced output that did not match the \
                 expected output."
                .to_string(),
            None,
            0.8,
            event.error_message.clone(),
        ),
        FailureType::Timeout => (
            "A test case or the full harness exceeded its time budget.".to_string(),
            None,
            0.9,
            event.error_message.clone(),
        ),
        FailureType::SecurityViolation => (
            "A disallowed side effect (network or filesystem write) was \
                 observed inside the sandbox."
                .to_string(),
            None,
            0.95,
            event.error_message.clone(),
        ),
    };
    Diagnosis {
        failure_type,
        root_cause,
        affected_symbol,
        confidence,
        evidence,
    }
}

// =======================================================================
// Repair strategies and actions
// =======================================================================

/// Strategy used to repair a diagnosed failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RepairStrategy {
    /// Fix a syntax or type error in capsule source.
    FixCompilation,
    /// Add a missing dependency to the capsule's transitive closure.
    AdjustDependencyClosure,
    /// Edit the capsule core symbol source to match expected behavior.
    ModifyCapsuleContent,
    /// Regenerate the capsule test harness expectations.
    RegenerateTestHarness,
    /// Raise per-test / harness timeouts.
    IncreaseTimeout,
    /// Escalate to human review (not automatically repairable).
    EscalateToHuman,
}

/// A concrete repair action derived from a diagnosis.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RepairAction {
    /// Kind of repair to perform.
    pub action_type: RepairStrategy,
    /// Symbol targeted by the repair, if any.
    pub target_symbol: Option<String>,
    /// Description of the modification to apply.
    pub modification: String,
    /// Rationale for the chosen repair.
    pub rationale: String,
    /// Confidence the repair will resolve the failure (0.0-1.0).
    pub confidence: f64,
}

/// Selects a repair strategy for a diagnosis.
pub fn apply_repair(diagnosis: &Diagnosis) -> RepairAction {
    match diagnosis.failure_type {
        FailureType::CompilationError => RepairAction {
            action_type: RepairStrategy::FixCompilation,
            target_symbol: diagnosis.affected_symbol.clone(),
            modification: "Correct syntax / type error in core symbol source.".to_string(),
            rationale: "Compilation must succeed before behavioral verification can run."
                .to_string(),
            confidence: diagnosis.confidence.min(0.8),
        },
        FailureType::MissingDependency => RepairAction {
            action_type: RepairStrategy::AdjustDependencyClosure,
            target_symbol: diagnosis.affected_symbol.clone(),
            modification: "Add the missing transitive dependency to the capsule closure and refresh the import graph signature."
                .to_string(),
            rationale: "Unresolved imports prevent compilation and execution."
                .to_string(),
            confidence: diagnosis.confidence,
        },
        FailureType::BehavioralMismatch => RepairAction {
            action_type: RepairStrategy::ModifyCapsuleContent,
            target_symbol: diagnosis.affected_symbol.clone(),
            modification: "Adjust core symbol source so extracted output matches the original implementation for failing inputs."
                .to_string(),
            rationale: "Behavioral parity with the original is required by P0 #5."
                .to_string(),
            confidence: (diagnosis.confidence * 0.9).clamp(0.0, 1.0),
        },
        FailureType::AssertionFailure => RepairAction {
            action_type: RepairStrategy::ModifyCapsuleContent,
            target_symbol: diagnosis.affected_symbol.clone(),
            modification: "Fix core symbol logic so test output matches expected output for the failing assertion."
                .to_string(),
            rationale: "Test assertions encode the expected behavior contract."
                .to_string(),
            confidence: diagnosis.confidence,
        },
        FailureType::Timeout => RepairAction {
            action_type: RepairStrategy::IncreaseTimeout,
            target_symbol: None,
            modification: "Raise per-test and harness timeout limits to allow the test case to complete."
                .to_string(),
            rationale: "Transient timeouts should not count as behavioral failure."
                .to_string(),
            confidence: 0.85,
        },
        FailureType::SecurityViolation => RepairAction {
            action_type: RepairStrategy::EscalateToHuman,
            target_symbol: None,
            modification: "No automatic repair: disallowed side effect requires human review of the capsule source."
                .to_string(),
            rationale: "Security violations are not auto-repairable by policy."
                .to_string(),
            confidence: 1.0,
        },
    }
}

/// Outcome of recording a repair attempt.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RepairOutcome {
    /// Repair action was selected and applied.
    Applied,
    /// Re-verification passed after repair.
    ReVerifiedPassed,
    /// Re-verification still failed after repair.
    ReVerifiedFailed,
    /// Escalated to human review.
    Escalated,
    /// Failure type is not automatically repairable.
    SkippedNotRepairable,
}

/// A single entry in the repair history.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RepairAttempt {
    /// 1-based attempt number.
    pub attempt_number: u32,
    /// Seconds since epoch when the attempt was made.
    pub timestamp_seconds: u64,
    /// Failure type diagnosed for this attempt.
    pub failure_type: FailureType,
    /// Diagnosis produced for this attempt.
    pub diagnosis: Diagnosis,
    /// Repair action selected.
    pub repair_action: RepairAction,
    /// Outcome of the attempt.
    pub outcome: RepairOutcome,
}

// =======================================================================
// Loop controller
// =======================================================================

/// Controls the self-correction loop boundaries and history.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoopController {
    /// Maximum number of automated repair attempts.
    pub max_attempts: u32,
    /// Current attempt number (0 means none started yet).
    pub current_attempt: u32,
    /// Failure types observed in chronological order.
    pub failure_history: Vec<FailureType>,
    /// All repair attempts with timestamps, actions, and outcomes.
    pub repair_history: Vec<RepairAttempt>,
}

impl LoopController {
    /// Create a new controller with the given attempt budget.
    pub fn new(max_attempts: u32) -> Self {
        Self {
            max_attempts,
            current_attempt: 0,
            failure_history: Vec::new(),
            repair_history: Vec::new(),
        }
    }

    /// Returns true if another repair attempt is permitted.
    ///
    /// Security violations are never auto-repairable, and the loop stops once
    /// `max_attempts` is reached.
    pub fn should_continue(&self, failure_type: FailureType) -> bool {
        if failure_type == FailureType::SecurityViolation {
            return false;
        }
        self.current_attempt < self.max_attempts
    }

    /// Returns true if the attempt budget is exhausted.
    pub fn is_exhausted(&self) -> bool {
        self.current_attempt >= self.max_attempts
    }

    /// Record an observed failure type.
    pub fn record_failure(&mut self, failure_type: FailureType) {
        self.failure_history.push(failure_type);
    }

    /// Record a completed repair attempt.
    pub fn record_attempt(&mut self, attempt: RepairAttempt) {
        self.current_attempt = attempt.attempt_number;
        self.repair_history.push(attempt);
    }
}

// =======================================================================
// Re-verification result
// =======================================================================

/// Result of re-verifying a capsule after a repair.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VerificationResult {
    /// True if the capsule passes all checks.
    pub passed: bool,
    /// Test harness report (P1 #3).
    pub test_report: VerificationReport,
    /// Behavioral verification result (P0 #5), when original source is available.
    pub behavioral_result: Option<BehavioralVerificationResult>,
    /// True if the result is strictly better than the previous attempt.
    pub improved: bool,
    /// True if the capsule was modified by the repair.
    pub changed: bool,
    /// Human-readable summary.
    pub summary: String,
}

// =======================================================================
// Self-corrector
// =======================================================================

/// Orchestrates the failure → repair → re-verify loop.
#[derive(Debug, Clone)]
pub struct SelfCorrector {
    /// Test runner used for re-verification (P1 #3).
    pub test_runner: TestRunner,
    /// Loop boundaries and history.
    pub loop_controller: LoopController,
    /// Minimum behavioral match score required to pass.
    pub behavioral_threshold: f64,
}

impl SelfCorrector {
    /// Create a new self-corrector with default test runner and attempt budget.
    pub fn new() -> Self {
        Self::with_config(
            TestRunner::with_defaults(crate::capsule_schema::LanguageRuntime::Rust),
            DEFAULT_MAX_ATTEMPTS,
        )
    }

    /// Create a self-corrector with a custom test runner and attempt budget.
    pub fn with_config(test_runner: TestRunner, max_attempts: u32) -> Self {
        Self {
            test_runner,
            loop_controller: LoopController::new(max_attempts),
            behavioral_threshold: DEFAULT_BEHAVIORAL_THRESHOLD,
        }
    }

    /// Diagnose the root cause of a failure event.
    pub fn diagnose_failure(&self, event: &FailureEvent) -> Diagnosis {
        diagnose_failure(event)
    }

    /// Select a repair action for a diagnosis.
    pub fn apply_repair(&self, diagnosis: &Diagnosis) -> RepairAction {
        apply_repair(diagnosis)
    }

    /// Re-verify a capsule after a repair: run the test harness and, when the
    /// original implementation source is available, run behavioral verification.
    pub fn re_verify(
        &self,
        capsule: &ExecutableCapsule,
        original_symbol: Option<&Symbol>,
        original_source: Option<&str>,
    ) -> VerificationResult {
        let test_report = self
            .test_runner
            .run_test_harness(&capsule.capsule_id, &capsule.test_harness);

        let mut behavioral_result = None;
        let mut behavioral_ok = true;
        if let (Some(sym), Some(src)) = (original_symbol, original_source) {
            if let Ok(result) = crate::behavioral_verification::verify_behavior(capsule, sym, src) {
                behavioral_ok = result.equivalence_check
                    && result.side_effect_check
                    && result.behavioral_match_score >= self.behavioral_threshold;
                behavioral_result = Some(result);
            } else {
                behavioral_ok = false;
            }
        }

        let tests_passed = test_report.all_passed;
        let passed = tests_passed && behavioral_ok;

        let changed = false; // re-verify itself does not modify the capsule
        let improved = tests_passed;
        let summary = if passed {
            format!(
                "Re-verification PASSED: {} tests passed, behavioral match {:.2}.",
                test_report.passed_count,
                behavioral_result
                    .as_ref()
                    .map(|r| r.behavioral_match_score)
                    .unwrap_or(0.0)
            )
        } else {
            format!(
                "Re-verification FAILED: {} passed, {} failed, {} errored, {} timed out.{}",
                test_report.passed_count,
                test_report.failed_count,
                test_report.error_count,
                test_report.timeout_count,
                if !behavioral_ok {
                    " behavioral check not satisfied."
                } else {
                    ""
                }
            )
        };

        VerificationResult {
            passed,
            test_report,
            behavioral_result,
            improved,
            changed,
            summary,
        }
    }

    /// Run the full self-correction loop from an initial failure event.
    ///
    /// Returns `LoopOutcome::Resolved` when re-verification passes within the
    /// attempt budget, or `LoopOutcome::Escalated` when the budget is exhausted
    /// or the failure is not auto-repairable.
    pub fn run_loop(
        &mut self,
        initial_event: FailureEvent,
        capsule: &mut ExecutableCapsule,
        original_symbol: Option<&Symbol>,
        original_source: Option<&str>,
    ) -> LoopOutcome {
        let event = initial_event;
        let failure_type = FailureClassifier::classify(&event);
        self.loop_controller.record_failure(failure_type);

        // If not repairable, escalate immediately.
        if !self.loop_controller.should_continue(failure_type) {
            let diagnosis = diagnose_failure(&event);
            return LoopOutcome::Escalated {
                attempts: self.loop_controller.current_attempt,
                reason: format!(
                    "failure type {:?} is not auto-repairable or budget exhausted",
                    failure_type
                ),
                last_diagnosis: diagnosis,
            };
        }

        loop {
            let diagnosis = diagnose_failure(&event);
            let action = apply_repair(&diagnosis);

            // Apply the repair to the capsule where concretely possible.
            let _changed = apply_repair_to_capsule(capsule, &action);

            let attempt = RepairAttempt {
                attempt_number: self.loop_controller.current_attempt + 1,
                timestamp_seconds: now_seconds(),
                failure_type: diagnosis.failure_type,
                diagnosis: diagnosis.clone(),
                repair_action: action.clone(),
                outcome: RepairOutcome::Applied,
            };
            self.loop_controller.record_attempt(attempt);

            // Re-verify after the repair.
            let result = self.re_verify(capsule, original_symbol, original_source);
            if result.passed {
                let last = self.loop_controller.repair_history.last_mut().unwrap();
                last.outcome = RepairOutcome::ReVerifiedPassed;
                return LoopOutcome::Resolved {
                    attempts: self.loop_controller.current_attempt,
                    final_report: result.test_report,
                };
            }

            let last = self.loop_controller.repair_history.last_mut().unwrap();
            last.outcome = RepairOutcome::ReVerifiedFailed;

            // If budget exhausted, escalate.
            if self.loop_controller.is_exhausted() {
                return LoopOutcome::Escalated {
                    attempts: self.loop_controller.current_attempt,
                    reason: "maximum repair attempts exhausted without passing re-verification"
                        .to_string(),
                    last_diagnosis: diagnosis,
                };
            }

            // Continue: feed the latest test report back as a new failure event.
            let next_event = FailureEvent {
                capsule_id: capsule.capsule_id.clone(),
                source: FailureSource::TestExecution,
                error_message: result.summary.clone(),
                test_report: Some(result.test_report),
                behavioral_result: result.behavioral_result.clone(),
                timestamp_seconds: now_seconds(),
            };
            let next_type = FailureClassifier::classify(&next_event);
            self.loop_controller.record_failure(next_type);
            if !self.loop_controller.should_continue(next_type) {
                return LoopOutcome::Escalated {
                    attempts: self.loop_controller.current_attempt,
                    reason: format!(
                        "failure type {:?} is not auto-repairable on retry",
                        next_type
                    ),
                    last_diagnosis: diagnose_failure(&next_event),
                };
            }
        }
    }
}

impl Default for SelfCorrector {
    fn default() -> Self {
        Self::new()
    }
}

/// Apply a repair action to a capsule in place where concretely possible.
///
/// Returns true if the capsule was modified. Source-level edits (FixCompilation,
/// ModifyCapsuleContent) require an external editor/model and are recorded but
/// not performed here; dependency-closure and timeout repairs are applied directly.
fn apply_repair_to_capsule(capsule: &mut ExecutableCapsule, action: &RepairAction) -> bool {
    match action.action_type {
        RepairStrategy::AdjustDependencyClosure => {
            if let Some(symbol) = &action.target_symbol {
                let already = capsule
                    .transitive_dependencies
                    .iter()
                    .any(|d| d.symbol_name == *symbol);
                if !already {
                    capsule.transitive_dependencies.push(TransitiveDependency {
                        symbol_id: format!("repair-{}", symbol),
                        symbol_name: symbol.clone(),
                        kind: "dependency".to_string(),
                        file_path: std::path::PathBuf::from(format!("src/{}.rs", symbol)),
                        semantic_rank_score: 0.0,
                        rationale: format!("added by self-correction: {}", action.modification),
                        depth: 1,
                    });
                    return true;
                }
            }
            false
        }
        RepairStrategy::IncreaseTimeout => {
            // Timeout is a runner/sandbox concern, not capsule content.
            false
        }
        RepairStrategy::FixCompilation
        | RepairStrategy::ModifyCapsuleContent
        | RepairStrategy::RegenerateTestHarness
        | RepairStrategy::EscalateToHuman => {
            // Source-level changes require an external editor/model; recorded only.
            false
        }
    }
}

// =======================================================================
// Loop outcome
// =======================================================================

/// Terminal outcome of the self-correction loop.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LoopOutcome {
    /// Re-verification passed within the attempt budget.
    Resolved {
        attempts: u32,
        final_report: VerificationReport,
    },
    /// Escalated to human review.
    Escalated {
        attempts: u32,
        reason: String,
        last_diagnosis: Diagnosis,
    },
}

// =======================================================================
// Tests
// =======================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::capsule_schema::{
        BehavioralSpecification, CoreSymbol, LanguageRuntime, TestCase, TestHarness,
    };
    use crate::model::{Symbol, SymbolKind};

    fn sample_symbol() -> Symbol {
        Symbol {
            id: "sym-1".to_string(),
            name: "format_number".to_string(),
            kind: SymbolKind::Function,
            file_path: std::path::PathBuf::from("src/format.rs"),
            start_byte: 0,
            end_byte: 10,
            start_line: 1,
            end_line: 2,
            parent_symbol_id: None,
        }
    }

    fn sample_core_symbol() -> CoreSymbol {
        CoreSymbol {
            symbol_id: "sym-1".to_string(),
            symbol_name: "format_number".to_string(),
            kind: "Function".to_string(),
            file_path: std::path::PathBuf::from("src/format.rs"),
            source_code: "pub fn format_number(n: i32) -> String { n.to_string() }".to_string(),
            semantic_profile: crate::capsule_schema::SemanticProfile {
                data_flow: crate::capsule_schema::DataFlowProfile {
                    def_use_chain_depth: 0.5,
                    parameter_binding_breadth: 0.5,
                    return_surface: 0.5,
                    global_reads: String::new(),
                    global_writes: String::new(),
                },
                effect_surface: crate::capsule_schema::EffectSurfaceProfile {
                    possible_external_effect: false,
                    possible_non_local_return: false,
                    configuration_dependent: false,
                    pure_computation: true,
                    async_execution: false,
                },
                usage_pattern: crate::capsule_schema::UsagePatternProfile {
                    entry_point: true,
                    helper: false,
                    library_api: false,
                    internal_utility: false,
                    testing_hook: false,
                },
                taxonomy: crate::capsule_schema::TaxonomyProfile {
                    feature_category: "format".to_string(),
                    confidence: 0.9,
                },
            },
            rank_score: 50.0,
        }
    }

    fn sample_case(id: &str, input: &str, expected: &str) -> TestCase {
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

    fn sample_harness() -> TestHarness {
        TestHarness {
            harness_id: "harness-1".to_string(),
            test_cases: vec![
                sample_case("t1", r#"{ "n": 42 }"#, r#""42""#),
                sample_case("t2", r#"{ "n": 7 }"#, r#""7""#),
                sample_case("t3", r#"{ "n": 100 }"#, r#""100""#),
            ],
            all_passed: false,
        }
    }

    fn sample_capsule() -> ExecutableCapsule {
        ExecutableCapsule {
            capsule_id: "capsule-1".to_string(),
            capability_id: "cap-1".to_string(),
            description: "format numbers".to_string(),
            schema_version: 1,
            core_symbol: sample_core_symbol(),
            transitive_dependencies: Vec::new(),
            test_harness: sample_harness(),
            behavioral_specification: BehavioralSpecification {
                pre_conditions: vec!["Valid input parameters".to_string()],
                post_conditions: vec!["Output matches expected result".to_string()],
                side_effects: Vec::new(),
                is_pure: true,
                required_runtime: Vec::new(),
            },
            import_graph_signature: "sig-v1".to_string(),
            semantic_ranking_summary: "summary".to_string(),
        }
    }

    fn error_event(capsule_id: &str, source: FailureSource, message: &str) -> FailureEvent {
        FailureEvent {
            capsule_id: capsule_id.to_string(),
            source,
            error_message: message.to_string(),
            test_report: None,
            behavioral_result: None,
            timestamp_seconds: now_seconds(),
        }
    }

    // ---- Failure classifier ----

    #[test]
    fn classifier_compilation_error() {
        let event = error_event(
            "c",
            FailureSource::Compilation,
            "error[E0432]: unexpected token",
        );
        assert_eq!(
            FailureClassifier::classify(&event),
            FailureType::CompilationError
        );
    }

    #[test]
    fn classifier_missing_dependency() {
        let event = error_event(
            "c",
            FailureSource::Compilation,
            "error: cannot find crate `serde` in this scope",
        );
        assert_eq!(
            FailureClassifier::classify(&event),
            FailureType::MissingDependency
        );
    }

    #[test]
    fn classifier_assertion_failure() {
        let report = VerificationReport {
            report_id: "r1".to_string(),
            capsule_id: "c".to_string(),
            test_results: Vec::new(),
            passed_count: 2,
            failed_count: 1,
            error_count: 0,
            timeout_count: 0,
            total_duration_ms: 100,
            all_passed: false,
            summary: "one failure".to_string(),
            side_effects: Vec::new(),
        };
        let event = FailureEvent {
            capsule_id: "c".to_string(),
            source: FailureSource::TestExecution,
            error_message: "output mismatch".to_string(),
            test_report: Some(report),
            behavioral_result: None,
            timestamp_seconds: now_seconds(),
        };
        assert_eq!(
            FailureClassifier::classify(&event),
            FailureType::AssertionFailure
        );
    }

    #[test]
    fn classifier_timeout() {
        let report = VerificationReport {
            report_id: "r1".to_string(),
            capsule_id: "c".to_string(),
            test_results: Vec::new(),
            passed_count: 0,
            failed_count: 0,
            error_count: 0,
            timeout_count: 1,
            total_duration_ms: 30000,
            all_passed: false,
            summary: "timeout".to_string(),
            side_effects: Vec::new(),
        };
        let event = FailureEvent {
            capsule_id: "c".to_string(),
            source: FailureSource::TestExecution,
            error_message: "killed by timeout".to_string(),
            test_report: Some(report),
            behavioral_result: None,
            timestamp_seconds: now_seconds(),
        };
        assert_eq!(FailureClassifier::classify(&event), FailureType::Timeout);
    }

    #[test]
    fn classifier_behavioral_mismatch() {
        let result = BehavioralVerificationResult {
            extracted_feature: sample_capsule(),
            original_feature: crate::behavioral_verification::OriginalFeature {
                symbol_id: "sym-1".to_string(),
                symbol_name: "format_number".to_string(),
                file_path: std::path::PathBuf::from("src/format.rs"),
                source_code: "pub fn format_number(n: i32) -> String { n.to_string() }".to_string(),
            },
            test_results: Vec::new(),
            behavioral_match_score: 0.6,
            equivalence_check: false,
            side_effect_check: true,
            verification_report: "mismatch".to_string(),
        };
        let event = FailureEvent {
            capsule_id: "c".to_string(),
            source: FailureSource::BehavioralVerification,
            error_message: "behavioral mismatch".to_string(),
            test_report: None,
            behavioral_result: Some(result),
            timestamp_seconds: now_seconds(),
        };
        assert_eq!(
            FailureClassifier::classify(&event),
            FailureType::BehavioralMismatch
        );
    }

    #[test]
    fn classifier_security_violation() {
        let report = VerificationReport {
            report_id: "r1".to_string(),
            capsule_id: "c".to_string(),
            test_results: Vec::new(),
            passed_count: 0,
            failed_count: 0,
            error_count: 0,
            timeout_count: 0,
            total_duration_ms: 10,
            all_passed: false,
            summary: "side effect".to_string(),
            side_effects: vec![crate::capsule_schema::SideEffectObservation {
                effect_type: "network_call".to_string(),
                description: "network call detected in test output".to_string(),
                file_path: None,
                timestamp: "0s".to_string(),
            }],
        };
        let event = FailureEvent {
            capsule_id: "c".to_string(),
            source: FailureSource::TestExecution,
            error_message: "network call".to_string(),
            test_report: Some(report),
            behavioral_result: None,
            timestamp_seconds: now_seconds(),
        };
        assert_eq!(
            FailureClassifier::classify(&event),
            FailureType::SecurityViolation
        );
    }

    // ---- Diagnosis ----

    #[test]
    fn diagnosis_has_root_cause_and_confidence() {
        let event = error_event("c", FailureSource::Compilation, "syntax error");
        let d = diagnose_failure(&event);
        assert_eq!(d.failure_type, FailureType::CompilationError);
        assert!(!d.root_cause.is_empty());
        assert!((0.0..=1.0).contains(&d.confidence));
        assert!(!d.evidence.is_empty());
    }

    // ---- Repair action selection ----

    #[test]
    fn repair_for_compilation_is_fix_compilation() {
        let d = Diagnosis {
            failure_type: FailureType::CompilationError,
            root_cause: "syntax error".to_string(),
            affected_symbol: Some("fmt".to_string()),
            confidence: 0.8,
            evidence: "err".to_string(),
        };
        let a = apply_repair(&d);
        assert_eq!(a.action_type, RepairStrategy::FixCompilation);
        assert_eq!(a.target_symbol.as_deref(), Some("fmt"));
        assert!(!a.modification.is_empty());
        assert!((0.0..=1.0).contains(&a.confidence));
    }

    #[test]
    fn repair_for_missing_dependency_adjusts_closure() {
        let d = Diagnosis {
            failure_type: FailureType::MissingDependency,
            root_cause: "missing dep".to_string(),
            affected_symbol: None,
            confidence: 0.9,
            evidence: "err".to_string(),
        };
        let a = apply_repair(&d);
        assert_eq!(a.action_type, RepairStrategy::AdjustDependencyClosure);
    }

    #[test]
    fn repair_for_security_violation_escalates() {
        let d = Diagnosis {
            failure_type: FailureType::SecurityViolation,
            root_cause: "network".to_string(),
            affected_symbol: None,
            confidence: 1.0,
            evidence: "net".to_string(),
        };
        let a = apply_repair(&d);
        assert_eq!(a.action_type, RepairStrategy::EscalateToHuman);
        assert_eq!(a.confidence, 1.0);
    }

    // ---- Loop controller boundaries ----

    #[test]
    fn controller_allows_attempts_under_budget() {
        let mut c = LoopController::new(3);
        assert!(c.should_continue(FailureType::AssertionFailure));
        assert!(!c.is_exhausted());
        c.record_attempt(RepairAttempt {
            attempt_number: 1,
            timestamp_seconds: 0,
            failure_type: FailureType::AssertionFailure,
            diagnosis: diagnose_failure(&error_event("c", FailureSource::Compilation, "e")),
            repair_action: apply_repair(&diagnose_failure(&error_event(
                "c",
                FailureSource::Compilation,
                "e",
            ))),
            outcome: RepairOutcome::Applied,
        });
        assert!(c.should_continue(FailureType::AssertionFailure));
    }

    #[test]
    fn controller_blocks_at_budget() {
        let mut c = LoopController::new(1);
        c.record_attempt(RepairAttempt {
            attempt_number: 1,
            timestamp_seconds: 0,
            failure_type: FailureType::AssertionFailure,
            diagnosis: diagnose_failure(&error_event("c", FailureSource::Compilation, "e")),
            repair_action: apply_repair(&diagnose_failure(&error_event(
                "c",
                FailureSource::Compilation,
                "e",
            ))),
            outcome: RepairOutcome::Applied,
        });
        assert!(c.is_exhausted());
        assert!(!c.should_continue(FailureType::AssertionFailure));
    }

    #[test]
    fn controller_blocks_security_violation_always() {
        let c = LoopController::new(10);
        assert!(!c.should_continue(FailureType::SecurityViolation));
    }

    // ---- apply_repair_to_capsule ----

    #[test]
    fn apply_dependency_closure_adds_missing_dependency() {
        let mut capsule = sample_capsule();
        let action = RepairAction {
            action_type: RepairStrategy::AdjustDependencyClosure,
            target_symbol: Some("helper_fn".to_string()),
            modification: "add helper_fn".to_string(),
            rationale: "missing import".to_string(),
            confidence: 0.9,
        };
        assert!(apply_repair_to_capsule(&mut capsule, &action));
        assert_eq!(capsule.transitive_dependencies.len(), 1);
        assert_eq!(capsule.transitive_dependencies[0].symbol_name, "helper_fn");
        // Duplicate is not re-added.
        assert!(!apply_repair_to_capsule(&mut capsule, &action));
        assert_eq!(capsule.transitive_dependencies.len(), 1);
    }

    // ---- SelfCorrector re-verify wiring ----

    #[test]
    fn self_corrector_new_defaults() {
        let sc = SelfCorrector::new();
        assert_eq!(sc.loop_controller.max_attempts, DEFAULT_MAX_ATTEMPTS);
        assert_eq!(sc.behavioral_threshold, DEFAULT_BEHAVIORAL_THRESHOLD);
    }

    #[test]
    fn re_verify_returns_result_structure() {
        let sc = SelfCorrector::new();
        let capsule = sample_capsule();
        let sym = sample_symbol();
        let src = "pub fn format_number(n: i32) -> String { n.to_string() }";
        // Docker is unavailable in unit tests, so tests report Error; passed=false.
        let result = sc.re_verify(&capsule, Some(&sym), Some(src));
        assert!(!result.passed);
        assert!(!result.summary.is_empty());
        assert!(result.behavioral_result.is_some());
    }

    // ---- run_loop escalation on security violation ----

    #[test]
    fn run_loop_escalates_security_violation_immediately() {
        let mut sc = SelfCorrector::new();
        let mut capsule = sample_capsule();
        let sym = sample_symbol();
        let src = "pub fn format_number(n: i32) -> String { n.to_string() }";
        let event = FailureEvent {
            capsule_id: "c".to_string(),
            source: FailureSource::TestExecution,
            error_message: "network call".to_string(),
            test_report: Some(VerificationReport {
                report_id: "r1".to_string(),
                capsule_id: "c".to_string(),
                test_results: Vec::new(),
                passed_count: 0,
                failed_count: 0,
                error_count: 0,
                timeout_count: 0,
                total_duration_ms: 10,
                all_passed: false,
                summary: "network".to_string(),
                side_effects: vec![crate::capsule_schema::SideEffectObservation {
                    effect_type: "network_call".to_string(),
                    description: "network call detected".to_string(),
                    file_path: None,
                    timestamp: "0s".to_string(),
                }],
            }),
            behavioral_result: None,
            timestamp_seconds: now_seconds(),
        };
        let outcome = sc.run_loop(event, &mut capsule, Some(&sym), Some(src));
        match outcome {
            LoopOutcome::Escalated {
                attempts, reason, ..
            } => {
                assert_eq!(attempts, 0);
                assert!(!reason.is_empty());
            }
            LoopOutcome::Resolved { .. } => panic!("security violation should escalate"),
        }
    }

    #[test]
    fn run_loop_respects_max_attempts() {
        let mut sc =
            SelfCorrector::with_config(TestRunner::with_defaults(LanguageRuntime::Rust), 1);
        let mut capsule = sample_capsule();
        let sym = sample_symbol();
        let src = "pub fn format_number(n: i32) -> String { n.to_string() }";
        // Compilation error -> repair attempted once -> re-verify fails (no Docker) -> exhausted -> escalate.
        let event = error_event("c", FailureSource::Compilation, "syntax error");
        let outcome = sc.run_loop(event, &mut capsule, Some(&sym), Some(src));
        match outcome {
            LoopOutcome::Escalated { attempts, .. } => {
                assert_eq!(attempts, 1);
            }
            LoopOutcome::Resolved { .. } => panic!("should escalate after exhausting budget"),
        }
        assert_eq!(sc.loop_controller.repair_history.len(), 1);
    }

    #[test]
    fn repair_history_tracks_timestamps_and_outcomes() {
        let mut sc =
            SelfCorrector::with_config(TestRunner::with_defaults(LanguageRuntime::Rust), 2);
        let mut capsule = sample_capsule();
        let sym = sample_symbol();
        let src = "pub fn format_number(n: i32) -> String { n.to_string() }";
        let event = error_event("c", FailureSource::Compilation, "syntax error");
        let _ = sc.run_loop(event, &mut capsule, Some(&sym), Some(src));
        let history = &sc.loop_controller.repair_history;
        assert!(!history.is_empty());
        for attempt in history {
            assert!(attempt.timestamp_seconds > 0);
            assert!(!attempt.diagnosis.root_cause.is_empty());
            assert!(!attempt.repair_action.modification.is_empty());
        }
    }
}
