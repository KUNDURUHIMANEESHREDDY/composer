P0 #9: Generalized Extraction Logic Design
============================================

Repository-agnostic extraction pipeline designed so the extraction pipeline works for ANY repository without modification, with all repository-specific knowledge supplied as configurable data, not code.

1. Repository-Agnostic Extraction Pipeline
   - Symbol detection: file extensions from configurable extension map; heuristics work across languages based on structural patterns, NOT repo-specific keyword lists
   - Import graphs: language-agnostic import detection via Tree-sitter parsers loaded dynamically; build directed HashMap<String, Vec<String>> (symbol_id → imported_symbol_ids)
   - Semantic profiles: 4D profiling (data_flow, effect_surface, usage_pattern, taxonomy) from code structure/features — no external models required

2. Generalized Feature Taxonomy
   - Feature categories: "format", "render", "resolve", "validate", "parse", "convert", "config", "entry", "utility", "api", "test"
   - Category determined by tokenizing symbol name, lowercasing, and matching tokens against configured trigger lists
   - Confidence = (matching tokens) / (total tokens in name)
   - New categories added via config (taxonomy.yaml) without code changes
   - Uncategorized symbols get feature_category="unknown", confidence=0.0

3. Config-Driven Extraction
   - extensions.yaml: Maps language identifiers to file extensions (add any extension without code changes)
   - import_patterns.yaml: Import statement patterns per language; captured groups extracted as symbol identifiers
   - taxonomy.yaml: Feature category definitions and triggers; new categories added without code changes
   - profile_weights.yaml: Optional 4D profiling weight adjustments (defaults: data_flow=0.35, effect_surface=0.30, usage_pattern=0.20, taxonomy=0.15)

4. Anti-Patterns to Avoid
   - ❌ Hardcoded file extension lists per language
   - ❌ Repo-specific symbol name lists
   - ❌ Language-specific AST traversal patterns hardcoded in core
   - ❌ Keyword-based ranking (original problem: "code" → Babel utilities)

5. Code vs Config Split
   - In CODE (core engine): 4D profiling framework, Tree-sitter AST traversal, semantic rank computation, category matching algorithm
   - In CONFIG (data files): extension maps, import patterns, category triggers, weight adjustments, new category definitions

6. Key Design Principles
   - Configuration First: varying knowledge in config files, not code
   - Generalized Patterns: token-based analysis, not keyword lists
   - Open-Ended: new languages/categories via config without code changes
   - No Repo-Specific Hardcoding: zero per-repository knowledge in core engine
   - Default Sensibility: sensible defaults bundled; overrides optional
   - Structural over Keyword: profiling based on code structure (AST, imports), not identifier names
   - Extensible by Design: designed for extension, not just current-state coverage