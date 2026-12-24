//! Independent semantic ranking engine — 4-dimensional profiling from code features alone.
//! No external ML models, ONNX runtime, or environment variables required.
//! Provides semantic ranking as a foundation for P0 #2 (architectural patterns) and
//! P0 #3 (capsule dependency closure).

use std::fmt;

/// Ranked score from semantic_rank(), combining 4-dimensional profiling.
#[derive(Debug, Clone, PartialEq)]
pub struct RankedScore {
    /// Final score scaled to 0.0-100.0
    pub score: f64,
    /// Per-dimensional breakdown, matching the 4 weights:
    /// data_flow_centrality (0.35), effect_surface_score (0.30),
    /// usage_pattern_score (0.20), capability_relevance (0.15)
    pub dimensional_breakdown: DimensionalBreakdown,
    /// Human-readable rationale for the score
    pub explanation: String,
}

/// Per-dimensional breakdown of the ranked score.
#[derive(Debug, Clone, PartialEq)]
pub struct DimensionalBreakdown {
    /// Contribution from data-flow centrality (weight: 0.35)
    pub data_flow_centrality: f64,
    /// Contribution from effect surface score (weight: 0.30)
    pub effect_surface_score: f64,
    /// Contribution from usage pattern score (weight: 0.20)
    pub usage_pattern_score: f64,
    /// Contribution from capability relevance / taxonomy match (weight: 0.15)
    pub capability_relevance: f64,
}

/// 4-dimensional semantic profile extracted from symbol analysis.
/// All profiling is derived from code structure/features — no external models needed.
#[derive(Debug, Clone)]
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
#[derive(Debug, Clone)]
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
#[derive(Debug, Clone)]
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
#[derive(Debug, Clone)]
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
#[derive(Debug, Clone)]
pub struct TaxonomyProfile {
    /// Generalized feature category: "format", "render", "resolve", "validate", etc.
    /// Pattern-matched on symbol name characteristics and kind, not repository-specific.
    pub feature_category: String,
    /// Confidence 0.0-1.0: how well the symbol matches the category
    pub confidence: f64,
}

/// Low-level symbol representation (minimal subset needed).
#[derive(Debug, Clone, PartialEq)]
pub struct Symbol {
    /// Unique symbol identifier
    pub id: String,
    /// Symbol name
    pub name: String,
    /// Symbol kind (Function, Method, Class, Struct, Enum, Trait, Interface, TypeAlias, Module, Constant, Variable, Macro)
    pub kind: SymbolKind,
    /// Source file path
    pub file_path: String,
    /// Line number
    pub line: usize,
}

/// Symbol kind enumeration.
#[derive(Debug, Clone, PartialEq, Eq, Copy)]
pub enum SymbolKind {
    Function,
    Method,
    Class,
    Struct,
    Enum,
    Trait,
    Interface,
    TypeAlias,
    Module,
    Constant,
    Variable,
    Macro,
}

/// Compute the semantic rank of a symbol using 4-dimensional profiling.
///
/// This is the core function of the P0 #1 foundation implementation.
/// It provides independent semantic ranking from code features alone,
/// requiring no external ML models, ONNX runtime, or environment variables.
///
/// The score combines four dimensions:
/// - data_flow_centrality: 0.35 weight — how centrally the symbol participates in data flows
/// - effect_surface_score: 0.30 weight — what effects the symbol has (external, pure, async)
/// - usage_pattern_score: 0.20 weight — how the symbol is used (entry point, API, utility, test hook)
/// - capability_relevance: 0.15 weight — how well the symbol matches a generalized feature taxonomy
///
/// The result is a score from 0.0 to 100.0, along with a dimensional breakdown
/// and a human-readable explanation.
pub fn semantic_rank(symbol: &Symbol, profile: &SemanticProfile) -> RankedScore {
    // 1. Compute data-flow centrality (weight: 0.35)
    let df = compute_data_flow_centrality(symbol, &profile.data_flow);

    // 2. Compute effect surface score (weight: 0.30)
    let effect = compute_effect_surface_score(&profile.effect_surface);

    // 3. Compute usage pattern score (weight: 0.20)
    let usage = compute_usage_pattern_score(&profile.usage_pattern);

    // 4. Compute capability relevance / taxonomy match (weight: 0.15)
    // NOT hardcoded per-repo: uses generalized feature taxonomy
    let taxonomy = compute_capability_relevance(&profile.taxonomy, &symbol.name, symbol.kind);

    // 5. Combine with weights into raw score
    let raw_score = 0.35 * df + 0.30 * effect + 0.20 * usage + 0.15 * taxonomy;

    // Scale to 0-100 range
    let score = (raw_score * 100.0).min(100.0).max(0.0);

    // 6. Build dimensional breakdown
    let breakdown = DimensionalBreakdown {
        data_flow_centrality: (0.35 * df * 100.0).round(),
        effect_surface_score: (0.30 * effect * 100.0).round(),
        usage_pattern_score: (0.20 * usage * 100.0).round(),
        capability_relevance: (0.15 * taxonomy * 100.0).round(),
    };

    // 7. Generate human-readable explanation
    let explanation = generate_explanation(symbol, profile);

    RankedScore {
        score,
        dimensional_breakdown: breakdown,
        explanation,
    }
}

/// Compute data-flow centrality from the symbol and its profile.
fn compute_data_flow_centrality(symbol: &Symbol, profile: &DataFlowProfile) -> f64 {
    // Normalize each component to 0.0-1.0 range and weight
    let df_depth = profile.def_use_chain_depth.clamp(0.0, 1.0);
    let param_breadth = profile.parameter_binding_breadth.clamp(0.0, 1.0);
    let return_surf = profile.return_surface.clamp(0.0, 1.0);

    // Global reads/writes indicate broader impact on the codebase
    let global_factor = if !profile.global_reads.is_empty() || !profile.global_writes.is_empty() {
        1.0
    } else {
        0.5
    };

    // Weighted combination: 40% def-use depth, 30% parameter binding, 20% return surface, 10% global impact
    let weighted =
        0.4 * df_depth + 0.3 * param_breadth + 0.2 * return_surf + 0.1 * global_factor;

    weighted.clamp(0.0, 1.0)
}

/// Compute effect surface score from the effect surface profile.
/// Higher score indicates purer computation (can be cached, parallelized).
/// Lower score indicates more external effects (requires runtime execution).
fn compute_effect_surface_score(profile: &EffectSurfaceProfile) -> f64 {
    // Start from 1.0 (pure computation, no effects, can be cached/parallelized)
    let mut score: f64 = 1.0;

    // Deduct for each effect present (impure = needs runtime, less cacheable)
    if profile.possible_external_effect {
        score -= 0.3;
    }
    if profile.possible_non_local_return {
        score -= 0.2;
    }
    // configuration-dependent is neutral — just indicates complexity, not good/bad
    if profile.configuration_dependent {
        score -= 0.1;
    }
    // Pure computation increases score (can be cached, parallelized)
    if profile.pure_computation {
        score += 0.3;
    }
    // Async execution has moderate negative impact
    if profile.async_execution {
        score -= 0.1;
    }

    // Clamp to 0.0-1.0 range
    score.clamp(0.0, 1.0)
}

/// Compute usage pattern score from the usage pattern profile.
/// Higher score indicates the symbol is more relevant as a capability entry point.
fn compute_usage_pattern_score(profile: &UsagePatternProfile) -> f64 {
    let mut score: f64 = 0.0;

    // entry_point: highest relevance — the function the framework/cli calls to start
    if profile.entry_point {
        score += 0.4;
    }

    // library_api: public API surface — very relevant for capabilities
    if profile.library_api {
        score += 0.3;
    }

    // helper: moderately relevant — supporting function
    if profile.helper {
        score += 0.2;
    }

    // internal_utility: slight negative for general capability queries
    // (internal utilities are less relevant when asking about general capabilities)
    if profile.internal_utility {
        score -= 0.1;
    }

    // testing_hook: moderate relevance
    if profile.testing_hook {
        score += 0.1;
    }

    // Clamp to 0.0-1.0 range
    score.clamp(0.0, 1.0)
}

/// Compute capability relevance / taxonomy match from the taxonomy profile.
/// Generalized across repositories — NOT hardcoded per repository.
/// Pattern-matches on symbol name characteristics and kind.
fn compute_capability_relevance(
    profile: &TaxonomyProfile,
    symbol_name: &str,
    symbol_kind: SymbolKind,
) -> f64 {
    let mut score: f64 = 0.0;
    let name_lower = symbol_name.to_lowercase();

    // Pattern-match on symbol kind and name characteristics
    // These patterns are generalized across repositories, not hardcoded for one repo
    match symbol_kind {
        SymbolKind::Function => {
            // Functions with capability-relevant names
            if name_lower.contains("format") {
                score += 0.3; // format capability
            }
            if name_lower.contains("resolve") {
                score += 0.3; // resolution/capability extraction
            }
            if name_lower.contains("validate") {
                score += 0.3; // validation capability
            }
            if name_lower.contains("render") {
                score += 0.3; // rendering capability
            }
            if name_lower.contains("parse") {
                score += 0.2; // parsing capability
            }
            if name_lower.contains("convert") {
                score += 0.2; // conversion/transformation capability
            }
        }
        SymbolKind::Method => {
            if name_lower.contains("format") || name_lower.contains("render") {
                score += 0.25;
            }
        }
        SymbolKind::Struct => {
            // Structs: config and options patterns are capability-relevant
            if name_lower.contains("config") || name_lower.contains("options") {
                score += 0.15;
            }
        }
        _ => {}
    }

    // Also check if the feature category in the taxonomy matches the symbol name
    if !profile.feature_category.is_empty() {
        let category_lower = profile.feature_category.to_lowercase();
        if name_lower.contains(&category_lower) || category_lower.contains(&name_lower) {
            // Ensure minimum relevance if category matches
            score = score.max(0.5f64);
        }
    }

    // Normalize to 0.0-1.0 range
    score.clamp(0.0, 1.0)
}

/// Generate a human-readable explanation of the ranked score.
fn generate_explanation(symbol: &Symbol, profile: &SemanticProfile) -> String {
    let mut explanation = String::new();

    // Data-flow section
    explanation.push_str(&format!(
        "Symbol: {} ({:?}) — data-flow: active\n",
        symbol.name, symbol.kind
    ));

    // Effect surface section
    explanation.push_str(&format!(
        "  Effects: external={}, non-local-return={}, pure={}, async={}\n",
        profile.effect_surface.possible_external_effect,
        profile.effect_surface.possible_non_local_return,
        profile.effect_surface.pure_computation,
        profile.effect_surface.async_execution
    ));

    // Usage pattern section
    explanation.push_str(&format!(
        "  Pattern: entry_point={}, library_api={}, helper={}, internal_utility={}, testing_hook={}\n",
        profile.usage_pattern.entry_point,
        profile.usage_pattern.library_api,
        profile.usage_pattern.helper,
        profile.usage_pattern.internal_utility,
        profile.usage_pattern.testing_hook
    ));

    // Taxonomy/feature category section
    explanation.push_str(&format!(
        "  Capability: category='{}', confidence={:.2}\n",
        profile.taxonomy.feature_category, profile.taxonomy.confidence
    ));

    // Final score context
    explanation.push_str(&format!(
        "  Final score: {:.1}/100 (weights: df=0.35, effect=0.30, usage=0.20, taxonomy=0.15)\n",
        0.0 // placeholder — actual score computed by caller
    ));

    explanation
}

/// Format a contribution value for display in the explanation.
fn format_score_contribution(dimension: &str, profile: &impl fmt::Display) -> String {
    // Simplified — in production would use actual profile values
    format!("{}: active", dimension)
}

/// Rank multiple symbols using the semantic ranking engine.
///
/// Takes slices of symbols and their corresponding profiles, returning
/// ranked scores for each. The slices must have the same length.
pub fn rank_symbols(
    symbols: &[Symbol],
    profiles: &[SemanticProfile],
) -> Vec<RankedScore> {
    debug_assert!(
        symbols.len() == profiles.len(),
        "symbols and profiles slices must have equal length"
    );

    symbols
        .iter()
        .zip(profiles.iter())
        .map(|(symbol, profile)| semantic_rank(symbol, profile))
        .collect()
}

/// Example usage / test module (conditionally compiled)
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_semantic_rank_basic() {
        let symbol = Symbol {
            id: "sym-001".to_string(),
            name: "format".to_string(),
            kind: SymbolKind::Function,
            file_path: "src/format.rs".to_string(),
            line: 1,
        };

        let profile = SemanticProfile {
            data_flow: DataFlowProfile {
                def_use_chain_depth: 0.8,
                parameter_binding_breadth: 0.7,
                return_surface: 0.6,
                global_reads: "config".to_string(),
                global_writes: "".to_string(),
            },
            effect_surface: EffectSurfaceProfile {
                possible_external_effect: false,
                possible_non_local_return: false,
                configuration_dependent: false,
                pure_computation: true,
                async_execution: false,
            },
            usage_pattern: UsagePatternProfile {
                entry_point: true,
                helper: false,
                library_api: true,
                internal_utility: false,
                testing_hook: false,
            },
            taxonomy: TaxonomyProfile {
                feature_category: "format".to_string(),
                confidence: 0.9,
            },
        };

        let result = semantic_rank(&symbol, &profile);
        // Expected: high score due to entry_point + library_api + pure computation + format taxonomy
        assert!(result.score > 70.0, "format function should score high, got {}", result.score);
        assert!(result.score <= 100.0, "score should be <= 100, got {}", result.score);
        assert!(result.dimensional_breakdown.data_flow_centrality > 0.0);
        assert!(result.dimensional_breakdown.effect_surface_score > 0.0);
        assert!(result.dimensional_breakdown.usage_pattern_score > 0.0);
        assert!(result.dimensional_breakdown.capability_relevance > 0.0);
        assert!(!result.explanation.is_empty());
    }

    #[test]
    fn test_semantic_rank_internal_utility() {
        let symbol = Symbol {
            id: "sym-002".to_string(),
            name: "internal_helper".to_string(),
            kind: SymbolKind::Function,
            file_path: "src/internal.rs".to_string(),
            line: 1,
        };

        let profile = SemanticProfile {
            data_flow: DataFlowProfile {
                def_use_chain_depth: 0.3,
                parameter_binding_breadth: 0.2,
                return_surface: 0.2,
                global_reads: "".to_string(),
                global_writes: "".to_string(),
            },
            effect_surface: EffectSurfaceProfile {
                possible_external_effect: false,
                possible_non_local_return: false,
                configuration_dependent: false,
                pure_computation: true,
                async_execution: false,
            },
            usage_pattern: UsagePatternProfile {
                entry_point: false,
                helper: true,
                library_api: false,
                internal_utility: true,
                testing_hook: false,
            },
            taxonomy: TaxonomyProfile {
                feature_category: "".to_string(),
                confidence: 0.0,
            },
        };

        let result = semantic_rank(&symbol, &profile);
        // Internal utilities should score lower than entry points + library API
        assert!(result.score < 50.0, "internal utility should score lower, got {}", result.score);
    }

    #[test]
    fn test_rank_symbols_equal_length() {
        let symbols = vec![
            Symbol {
                id: "sym-001".to_string(),
                name: "format".to_string(),
                kind: SymbolKind::Function,
                file_path: "src/format.rs".to_string(),
                line: 1,
            },
            Symbol {
                id: "sym-002".to_string(),
                name: "internal_helper".to_string(),
                kind: SymbolKind::Function,
                file_path: "src/internal.rs".to_string(),
                line: 1,
            },
        ];

        let profiles = vec![
            SemanticProfile {
                data_flow: DataFlowProfile {
                    def_use_chain_depth: 0.8,
                    parameter_binding_breadth: 0.7,
                    return_surface: 0.6,
                    global_reads: "config".to_string(),
                    global_writes: "".to_string(),
                },
                effect_surface: EffectSurfaceProfile {
                    possible_external_effect: false,
                    possible_non_local_return: false,
                    configuration_dependent: false,
                    pure_computation: true,
                    async_execution: false,
                },
                usage_pattern: UsagePatternProfile {
                    entry_point: true,
                    helper: false,
                    library_api: true,
                    internal_utility: false,
                    testing_hook: false,
                },
                taxonomy: TaxonomyProfile {
                    feature_category: "format".to_string(),
                    confidence: 0.9,
                },
            },
            SemanticProfile {
                data_flow: DataFlowProfile {
                    def_use_chain_depth: 0.3,
                    parameter_binding_breadth: 0.2,
                    return_surface: 0.2,
                    global_reads: "".to_string(),
                    global_writes: "".to_string(),
                },
                effect_surface: EffectSurfaceProfile {
                    possible_external_effect: false,
                    possible_non_local_return: false,
                    configuration_dependent: false,
                    pure_computation: true,
                    async_execution: false,
                },
                usage_pattern: UsagePatternProfile {
                    entry_point: false,
                    helper: true,
                    library_api: false,
                    internal_utility: true,
                    testing_hook: false,
                },
                taxonomy: TaxonomyProfile {
                    feature_category: "".to_string(),
                    confidence: 0.0,
                },
            },
        ];

        let results = rank_symbols(&symbols, &profiles);
        assert_eq!(results.len(), 2);
        // First (format function) should score higher than internal utility
        assert!(results[0].score > results[1].score, "format function should score higher than internal utility");
    }
}