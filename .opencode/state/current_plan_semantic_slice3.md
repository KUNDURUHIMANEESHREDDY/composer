# Semantic/Graph Depth - Slice 3: Type-Inference (impl items + inheritance)

## Authorization
- Superseded: AGENTS.md P0 freeze on feature expansion (overridden per user decision for Slice 1; Slice 2/3 continue under that override).
- Slice 2 finding: receiver-type scoping for classes already works via parent_symbol_id (zero production change needed). Gaps: Rust impl_item not detected as a symbol, Python inheritance not modeled, signature-based disambiguation infeasible without call-site argument capture (deferred).
- User decision (2026-12-25): proceed with Slice 3 - impl_item detection + inheritance modeling. Signature-based disambiguation deferred (requires call-site argument capture, not in this architecture).

## Investigation Report

### Conventions in scope
- AGENTS.md: "No benchmark-specific hardcoding or simulated success." / "Native resolvers and CI scans already exist; do not duplicate them." / "Prefer maintained upstream implementations and reuse existing adapters."
- House style (analyzer.rs:572-576): unresolved rather than guessing.
- Gates: cargo test --workspace --locked --offline, cargo fmt --all -- --check, cargo clippy --workspace --all-targets -- -D warnings.

### Existing objects this change extends
- parser.rs: symbol_kind (line 218) returns None for Rust impl_item - impl blocks invisible. symbol_for_node (line 150): name_node = child_by_field_name("name")? - impl_item has no name field (target type is in self_type field), so even if symbol_kind returned Some, the symbol would be skipped. call_target_name (line 605) strips self./this. receiver prefixes - confirmed working.
- model.rs: Symbol (line 34): id, name, kind, file_path, start_byte, end_byte, start_line, end_line, parent_symbol_id. No super_symbol_ids - no field for inheritance bases. SymbolKind (line 48): no ImplBlock variant. GRAPH_SCHEMA_VERSION=2 (line 7).
- boundary.rs: kind_weight match (line 374) exhaustive over SymbolKind - new variant requires new arm. Symbol::kind_name (line 419) exhaustive match - new variant requires new arm.
- analyzer.rs: resolve_symbol_reference (line 352) already does parent_symbol_id equality matching - works for impl blocks once they are symbols; needs super-class walk for inheritance. Symbol.id = sym-<sha256(path, kind, name, start_byte)> (parser.rs:195-203) - deterministic, no ID generation changes needed.

### Genuinely new surface
1. SymbolKind::ImplBlock variant (model.rs) - serializes as "impl_block".
2. Symbol.super_symbol_ids: Vec<String> with #[serde(default)] (model.rs) - backward compatible, no schema bump.
3. parser.rs: symbol_kind returns Some(SymbolKind::ImplBlock) for Rust impl_item; symbol_for_node extracts impl target type from self_type field (not name).
4. parser.rs: extract Python class_definition bases field base names; emit as ParsedSource class_bases after symbol creation; analyzer resolves names to IDs via symbols_by_name.
5. analyzer.rs: post-collection pass resolves Python base class names to symbol IDs and sets super_symbol_ids. resolve_symbol_reference super-class walk - walk caller's super_symbol_ids to find methods in super types if no same-type match.
6. boundary.rs: kind_weight + kind_name arms for ImplBlock (weight 1.1 near Trait, name "impl block").

### Deferred (out of scope)
- Signature-based disambiguation: requires call-site argument capture (call_target_name discards args) + parameter type storage on Symbol. Not feasible in this slice.
- TS interface implementation / extends. Rust trait bounds / generic parameters. impl Trait for Type - bounded to impl Type {} only; trait impls unresolved.

### Stored vs derived vs projected
- super_symbol_ids: stored on Symbol (derived from source bases at analysis time).
- ImplBlock kind: stored on Symbol.
- All derived at analysis time, stored in existing graph JSON. No schema bump (#[serde(default)] on new field; enum variant additive).

### Producers and consumers
- Producer: parser.rs (impl symbols, class base names) + analyzer.rs (inheritance linking, super-walk in resolve_symbol_reference). Consumer: resolve_symbol_reference (same), boundary.rs capsule scoring, generate_capsule.rs. No orphan symbols.

### Open questions
None blocking. Bounded: Rust impl Trait for Type unresolved; Python multi-level inheritance one level only; TS inheritance deferred.

## Tasks

### Task 1 - Rust impl_item -> SymbolKind::ImplBlock (parser.rs + model.rs + boundary.rs)
Intent: methods inside impl Foo { ... } blocks are grouped under an impl-block symbol so same-receiver scoping works for Rust.
- model.rs: add SymbolKind::ImplBlock variant.
- parser.rs symbol_kind: impl_item -> Some(SymbolKind::ImplBlock) for Rust.
- parser.rs symbol_for_node: for impl_item, extract name from self_type field instead of name field.
- boundary.rs: add ImplBlock arms to kind_weight (weight 1.1 near Trait) and kind_name ("impl block").
- Tests: Rust same-impl method preference; cross-impl ambiguity (impl Foo vs impl Bar both define method).
- Producer: impl symbols in parser.rs. Consumer: resolve_symbol_reference parent matching (existing).

### Task 2 - Python inheritance bases (model.rs + parser.rs + analyzer.rs)
Intent: class Child(Parent) links Child to Parent so inherited methods resolve.
- model.rs: add Symbol.super_symbol_ids: Vec<String> with #[serde(default)].
- parser.rs: extract class_definition bases field base names -> emit as ParsedSource class_bases: Vec<(symbol_id, Vec<String>)> after symbol creation. Analyzer resolves names -> IDs.
- analyzer.rs: post-collection pass resolves base class names to symbol IDs (same file, kind=Class) and sets super_symbol_ids.
- analyzer.rs resolve_symbol_reference: super-class walk - walk caller's super_symbol_ids, find methods in super types if no same-type match.
- Tests: Python inherited method resolves to parent class; multi-level (grandparent); ambiguous when two parents define same method.
- Producer: inheritance links in analyzer.rs. Consumer: resolve_symbol_reference.

### Task 3 - Docs + gates
- README: narrow compiler-grade symbol resolution limitation (keep traits/generics/macros, remove impl/inheritance now handled).
- docs/architecture/repository-intelligence.md: update Known gaps.
- Gates: cargo fmt --all -- --check, cargo clippy -p composer-intelligence --all-targets -- -D warnings, cargo test -p composer-intelligence --locked --offline, then workspace cargo test --workspace --locked --offline.

## Out of scope
Signature-based disambiguation (needs call-site args), impl Trait for Type, TS inheritance, traits/generics/macros, embedding ranking.
