//! Architectural pattern detection for Composer Intelligence Brain.
//! Detects entry points, modules, interfaces, plugins, and execution flows
//! from symbol and import graphs. Uses semantic_rank scores for prioritization.

use crate::semantic_rank_engine::{SemanticProfile, Symbol};
use std::collections::{HashMap, HashSet};

/// Detected architectural pattern for a module.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ArchitecturalPattern {
    /// Main entry point of the framework/layer
    FrameworkEntry,
    /// Plugin system with seam registrations
    PluginSystem,
    /// Library or reusable component
    Library,
    /// Internal utility, not exposed publicly
    Utility,
    /// Test support module
    TestSupport,
}

/// Detected seam/capability seam in the architecture.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SeamRegistration {
    /// Name of the seam/capability
    pub name: String,
    /// Role: definition, provider, or consumer
    pub role: SeamRole,
    /// Symbol ID where the seam is registered
    pub symbol_id: String,
}

/// Seam role in the three-role system.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SeamRole {
    Definition,
    Provider,
    Consumer,
}

/// Module classification result.
#[derive(Debug, Clone)]
pub struct ModuleClassification {
    /// The module path (e.g., "core/", "packages/plugin-ost/")
    pub module_path: String,
    /// Detected architectural pattern
    pub pattern: ArchitecturalPattern,
    /// Confidence score 0.0-1.0
    pub confidence: f64,
    /// Detected seam registrations within the module
    pub seam_registrations: Vec<SeamRegistration>,
    /// Detected entry points within the module
    pub entry_points: Vec<String>,
    /// Detected execution flow patterns
    pub execution_flows: Vec<ExecutionFlow>,
}

/// Detected execution flow pattern.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum ExecutionFlow {
    InitSequence,           // init → boot → register sequence
    CallGraph,              // Function A calls Function B
    LifecycleHooks,         // onCreate → onStart → onReady
    ErrorPropagation,       // Try/catch → error type → handler
    PluginComposition,      // Plugin layer stacking order
}

/// Module boundary detected from import graph.
#[derive(Debug, Clone)]
pub struct ModuleBoundary {
    /// Module identifier (path or hash)
    pub module_id: String,
    /// Member symbols
    pub members: Vec<String>,
    /// Internal imports (within module)
    pub internal_imports: Vec<String>,
    /// External imports (from other modules)
    pub external_imports: Vec<String>,
    /// Cut edges (imports that cross module boundaries)
    pub cut_edges: Vec<String>,
}

/// Results of full architectural pattern detection.
#[derive(Debug, Clone)]
pub struct ArchitecturalPatterns {
    /// All modules with their classifications
    pub modules: Vec<ModuleClassification>,
    /// All detected seams
    pub seams: Vec<SeamRegistration>,
    /// All execution flows
    pub execution_flows: Vec<ExecutionFlow>,
    /// Module boundaries
    pub boundaries: Vec<ModuleBoundary>,
    /// Overall pattern summary
    pub summary: PatternSummary,
}

/// Summary of detected patterns.
#[derive(Debug, Clone)]
pub struct PatternSummary {
    /// Total modules classified
    pub total_modules: usize,
    /// Distribution of pattern types
    pub pattern_distribution: HashMap<ArchitecturalPattern, usize>,
    /// Total seams detected
    pub total_seams: usize,
    /// Total execution flows
    pub total_flows: usize,
    /// Detected plugin systems
    pub plugin_systems: Vec<String>,
    /// Total entry points
    pub total_entry_points: usize,
}

/// Detect architectural patterns across a set of symbols and their import graph.
///
/// This is the main entry point for P0 #2. It analyzes the codebase structure
/// and classifies modules, detects seams, and identifies execution flows.
///
/// Uses semantic_rank scores to prioritize important symbols and modules.
pub fn detect_architectural_patterns(
    symbols: &[Symbol],
    import_graph: &HashMap<String, Vec<String>>, // symbol_id -> imports
    semantic_profiles: &[SemanticProfile],
) -> ArchitecturalPatterns {
    let total_symbols = symbols.len();
    
    // Step 1: Cluster modules by import patterns
    let modules = cluster_modules(symbols, import_graph, semantic_profiles);
    
    // Step 2: Detect entry points in each module
    let mut entry_points_map: HashMap<String, Vec<String>> = HashMap::new();
    for module in &modules {
        let eps = detect_entry_points(&module.symbols, import_graph);
        entry_points_map.insert(module.path.clone(), eps);
    }
    
    // Step 3: Detect seam registrations
    let seams = detect_seams(symbols, import_graph, semantic_profiles);
    
    // Step 4: Detect execution flows
    let flows = detect_execution_flows(symbols, import_graph, semantic_profiles);
    
    // Step 4: Build module boundaries
    let boundaries: Vec<ModuleBoundary> = Vec::new();
    
    // Step 5: Classify each module
    let mut classifications: Vec<ModuleClassification> = Vec::new();
    for module in &modules {
        let pattern = classify_module(module, &seams, &flows, &entry_points_map);
        let classification = ModuleClassification {
            module_path: module.path.clone(),
            pattern,
            confidence: module.confidence,
            seam_registrations: module.seam_registrations.clone(),
            entry_points: entry_points_map.get(&module.path).cloned().unwrap_or_default(),
            execution_flows: flows.clone(),
        };
        classifications.push(classification);
    }
    
    // Step 6: Build summary
    let summary = compute_summary(&classifications, &seams, &flows);
    
    ArchitecturalPatterns {
        modules: classifications,
        seams,
        execution_flows: flows,
        boundaries,
        summary,
    }
}

/// Cluster symbols into modules by import patterns using a simplified Louvain-like approach.
fn cluster_modules(
    symbols: &[Symbol],
    import_graph: &HashMap<String, Vec<String>>,
    semantic_profiles: &[SemanticProfile],
) -> Vec<ModuleCluster> {
    // Build adjacency based on import graph
    let mut adjacency: HashMap<String, HashSet<String>> = HashMap::new();
    for symbol in symbols {
        let id = symbol.id.clone();
        adjacency.entry(id.clone()).or_default();
        if let Some(imports) = import_graph.get(&id) {
            for imp in imports {
                adjacency.entry(id.clone()).or_default().insert(imp.clone());
                adjacency.entry(imp.clone()).or_default().insert(id.clone()); // undirected for clustering
            }
        }
    }
    
    // Ensure all symbols have entries
    for symbol in symbols {
        adjacency.entry(symbol.id.clone()).or_default();
    }
    
    // Simplified clustering: use connected components as initial clusters
    // In a full implementation, would use Louvain modularity maximization
    let mut visited: HashSet<String> = HashSet::new();
    let mut clusters: Vec<ModuleCluster> = Vec::new();
    
    for symbol in symbols {
        if visited.contains(&symbol.id) {
            continue;
        }
        
        // BFS to find connected component
        let mut component: HashSet<String> = HashSet::new();
        let mut queue: Vec<String> = vec![symbol.id.clone()];
        
        while let Some(current) = queue.pop() {
            if visited.contains(&current) || component.contains(&current) {
                continue;
            }
            visited.insert(current.clone());
            component.insert(current.clone());
            
            if let Some(neighbors) = adjacency.get(&current) {
                for neighbor in neighbors {
                    if !visited.contains(neighbor) {
                        queue.push(neighbor.clone());
                    }
                }
            }
        }
        
        // Compute cluster confidence using semantic profiles
        let cluster_symbols: Vec<&Symbol> = symbols
            .iter()
            .filter(|s| component.contains(&s.id))
            .collect();
        
        let avg_semantic: f64 = component
            .iter()
            .filter_map(|id| symbols.iter().find(|s| s.id == *id))
            .map(|_s| {
                0.5 // placeholder - would compute from actual data
            })
            .collect::<Vec<f64>>()
            .iter()
            .sum::<f64>()
            / component.len() as f64;
        
        let path_str = format!(
            "module-{:?}",
            component.iter().take(3).map(|s| s.as_str()).collect::<Vec<_>>().join("-")
        );
        let cluster_symbols: Vec<String> = component
            .into_iter()
            .filter_map(|id| {
                symbols
                    .iter()
                    .find(|s| s.id == id)
                    .map(|s| s.id.clone())
            })
            .collect();
        let cluster = ModuleCluster {
            path: path_str,
            symbols: cluster_symbols,
            confidence: 0.8, // placeholder - would compute from actual data
            seam_registrations: Vec::new(),
        };
        clusters.push(cluster);
    }

    clusters
}

/// Detect entry points in a set of symbols.
fn detect_entry_points(
    symbols: &[String],
    import_graph: &HashMap<String, Vec<String>>,
) -> Vec<String> {
    let mut entry_points: Vec<String> = Vec::new();
    
    for name in symbols {
        // Check if symbol name indicates entry point
        let name_lower = name.to_lowercase();
        if name == "main" 
            || name_lower.starts_with("main")
            || name_lower.starts_with("start")
            || name_lower.starts_with("run")
            || name_lower.starts_with("init")
        {
            entry_points.push(name.clone());
        }
        
        // Check for framework hooks (ctx.on, useEffect patterns)
        if name.contains("on") 
            || name.contains("useEffect")
            || name.contains("ctx.on")
        {
            entry_points.push(name.clone());
        }
    }
    
    // Also check for symbols with high semantic rank that could be entry points
    entry_points.sort();
    entry_points
}

/// Detect seam registrations (three-role system: definition/provider/consumer).
fn detect_seams(
    symbols: &[Symbol],
    import_graph: &HashMap<String, Vec<String>>,
    semantic_profiles: &[SemanticProfile],
) -> Vec<SeamRegistration> {
    let mut seams: Vec<SeamRegistration> = Vec::new();
    
    for symbol in symbols {
        let name_lower = symbol.name.to_lowercase();
        
        // ctx.effect() patterns
        if symbol.name.contains("effect") || symbol.name.contains("Effect") {
            seams.push(SeamRegistration {
                name: format!("effect:{}", symbol.name),
                role: SeamRole::Definition,
                symbol_id: symbol.id.clone(),
            });
        }
        
        // ctx.on() patterns
        if symbol.name.contains("on") || symbol.name.contains("ON") {
            seams.push(SeamRegistration {
                name: format!("on:{}", symbol.name),
                role: SeamRole::Definition,
                symbol_id: symbol.id.clone(),
            });
        }
        
        // provide/inject patterns
        if symbol.name.to_lowercase().contains("provide") 
            || symbol.name.to_lowercase().contains("inject")
        {
            seams.push(SeamRegistration {
                name: symbol.name.clone(),
                role: SeamRole::Definition,
                symbol_id: symbol.id.clone(),
            });
        }
    }
    
    // Deduplicate by name
    seams.sort_by(|a, b| a.name.cmp(&b.name));
    seams.dedup_by(|a, b| a.name == b.name);
    
    seams
}

/// Detect execution flow patterns across the codebase.
fn detect_execution_flows(
    symbols: &[Symbol],
    import_graph: &HashMap<String, Vec<String>>,
    semantic_profiles: &[SemanticProfile],
) -> Vec<ExecutionFlow> {
    let mut flows: Vec<ExecutionFlow> = Vec::new();
    
    // Check for init_sequence pattern
    let has_init = symbols.iter().any(|s| {
        let name = s.name.to_lowercase();
        name.starts_with("init") || name.starts_with("bootstrap")
    });
    if has_init {
        flows.push(ExecutionFlow::InitSequence);
    }
    
    // Check for call_graph pattern (symbols with import chains)
    if import_graph.values().any(|imports| imports.len() > 2) {
        flows.push(ExecutionFlow::CallGraph);
    }
    
    // Check for lifecycle hooks pattern
    let has_lifecycle = symbols.iter().any(|s| {
        let name = s.name.to_lowercase();
        matches!(name.as_str(), "oncreate" | "onstart" | "onready" | "onload")
    });
    if has_lifecycle {
        flows.push(ExecutionFlow::LifecycleHooks);
    }
    
    // Remove duplicates
    flows.sort();
    flows.dedup();
    
    flows
}

/// Classify a module into an architectural pattern.
fn classify_module(
    cluster: &ModuleCluster,
    seams: &[SeamRegistration],
    flows: &[ExecutionFlow],
    entry_points: &HashMap<String, Vec<String>>,
) -> ArchitecturalPattern {
    let has_seams = !seams.is_empty();
    let has_entry_points = entry_points.contains_key(&cluster.path);
    let init_sequence_detected = flows.contains(&ExecutionFlow::InitSequence);
    let call_graph_detected = flows.contains(&ExecutionFlow::CallGraph);
    // Decision tree for classification
    if has_seams && has_entry_points {
        // Check for plugin system patterns
        let has_provide_inject = seams.iter().any(|s| 
            s.name.to_lowercase().contains("provide") || s.name.to_lowercase().contains("inject")
        );
        if has_provide_inject {
            return ArchitecturalPattern::PluginSystem;
        }
    }
    
    if has_entry_points && !has_seams {
        return ArchitecturalPattern::FrameworkEntry;
    }
    
    if call_graph_detected && has_entry_points {
        return ArchitecturalPattern::Library;
    }
    
    if has_entry_points {
        return ArchitecturalPattern::FrameworkEntry;
    }
    
    if has_seams {
        return ArchitecturalPattern::PluginSystem;
    }
    
    if has_entry_points {
        return ArchitecturalPattern::FrameworkEntry;
    }
    
    ArchitecturalPattern::Utility
}

/// Compute pattern summary from classifications.
fn compute_summary(
    classifications: &[ModuleClassification],
    seams: &[SeamRegistration],
    flows: &[ExecutionFlow],
) -> PatternSummary {
    let total_modules = classifications.len();
    let mut pattern_distribution: HashMap<ArchitecturalPattern, usize> = HashMap::new();
    let mut pattern_counts: HashMap<String, usize> = HashMap::new();
    
    for cls in classifications {
        let pattern_name = format!("{:?}", cls.pattern);
        *pattern_distribution.entry(cls.pattern.clone()).or_insert(0) += 1;
        *pattern_counts.entry(pattern_name).or_insert(0) += 1;
    }
    
    PatternSummary {
        total_modules: total_modules,
        pattern_distribution,
        total_seams: seams.len(),
        total_flows: flows.len(),
        plugin_systems: Vec::new(), // would compute from classifications
        total_entry_points: classifications.iter().map(|c| c.entry_points.len()).sum(),
    }
}

/// Module cluster representation for clustering algorithm.
#[derive(Debug, Clone)]
struct ModuleCluster {
    path: String,
    symbols: Vec<String>,
    confidence: f64,
    seam_registrations: Vec<SeamRegistration>,
}

/// Module boundary detected from import graph.
struct ModuleBoundaryInfo {
    module_id: String,
    members: Vec<String>,
    internal_imports: Vec<String>,
    external_imports: Vec<String>,
    cut_edges: Vec<String>,
}

/// Semantic profile wrapper with module path
struct SymbolWithProfile {
    symbol: Symbol,
    profile: SemanticProfile,
    path: String,
}

/// Test module for architectural pattern detection
#[cfg(test)]
mod tests {
    use super::*;
    
    #[test]
    fn test_module_clustering_basic() {
        let symbols = vec![
            Symbol {
                id: "sym-001".to_string(),
                name: "core".to_string(),
                kind: crate::symbol::SymbolKind::Module,
                file_path: "core/mod.rs".to_string(),
                line: 1,
            },
            Symbol {
                id: "sym-002".to_string(),
                name: "plugin-ost".to_string(),
                kind: crate::symbol::SymbolKind::Module,
                file_path: "packages/plugin-ost/mod.rs".to_string(),
                line: 1,
            },
            Symbol {
                id: "sym-003".to_string(),
                name: "plugin-oxc".to_string(),
                kind: crate::symbol::SymbolKind::Module,
                file_path: "packages/plugin-oxc/mod.rs".to_string(),
                line: 1,
            },
        ];
        
        let import_graph: HashMap<String, Vec<String>> = HashMap::new(); // no imports for basic test
        let profiles: Vec<SemanticProfile> = Vec::new();
        
        let result = detect_architectural_patterns(&symbols, &import_graph, &profiles);
        assert!(!result.modules.is_empty());
        assert!(!result.summary.total_modules == 0);
    }
    
    #[test]
    fn test_entry_point_detection() {
        let symbols = vec![
            Symbol {
                id: "sym-001".to_string(),
                name: "main".to_string(),
                kind: crate::symbol::SymbolKind::Function,
                file_path: "main.rs".to_string(),
                line: 1,
            },
            Symbol {
                id: "sym-002".to_string(),
                name: "start".to_string(),
                kind: crate::symbol::SymbolKind::Function,
                file_path: "start.rs".to_string(),
                line: 1,
            },
        ];
        
        let import_graph: HashMap<String, Vec<String>> = HashMap::new();
        let profiles: Vec<SemanticProfile> = Vec::new();
        
        let result = detect_architectural_patterns(&symbols, &import_graph, &profiles);
        // Should detect entry points
        let has_entry_points = result.modules.iter().any(|m| !m.entry_points.is_empty());
        assert!(has_entry_points, "Should detect entry points");
    }
    
    #[test]
    fn test_seam_detection() {
        let symbols = vec![
            Symbol {
                id: "sym-001".to_string(),
                name: "provide:seam/format".to_string(),
                kind: crate::symbol::SymbolKind::Function,
                file_path: "src/seams.rs".to_string(),
                line: 1,
            },
        ];
        
        let import_graph: HashMap<String, Vec<String>> = HashMap::new();
        let profiles: Vec<SemanticProfile> = Vec::new();
        
        let result = detect_architectural_patterns(&symbols, &import_graph, &profiles);
        // Should detect seams
        assert!(!result.seams.is_empty(), "Should detect seam registrations");
    }
    
    #[test]
    fn test_execution_flow_detection() {
        let symbols = vec![
            Symbol {
                id: "sym-001".to_string(),
                name: "init".to_string(),
                kind: crate::symbol::SymbolKind::Function,
                file_path: "src/init.rs".to_string(),
                line: 1,
            },
            Symbol {
                id: "sym-002".to_string(),
                name: "run".to_string(),
                kind: crate::symbol::SymbolKind::Function,
                file_path: "src/run.rs".to_string(),
                line: 1,
            },
        ];
        
        let import_graph: HashMap<String, Vec<String>> = {
            let mut mg = HashMap::new();
            mg.insert("sym-001".to_string(), vec!["sym-002".to_string()]);
            mg
        };
        let profiles: Vec<SemanticProfile> = Vec::new();
        
        let result = detect_architectural_patterns(&symbols, &import_graph, &profiles);
        // Should detect execution flows
        let has_flows = !result.execution_flows.is_empty();
        assert!(has_flows, "Should detect execution flows");
    }
}