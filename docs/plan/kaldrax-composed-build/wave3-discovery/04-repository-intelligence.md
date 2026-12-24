# Discovery Report — repository-intelligence

Capability id: repository-intelligence
Capability name: Repository Intelligence (Multi-language Parsing & Dependency Graph)
Plan id: kaldrax-composed-build
Task id: t4
Wave: 3
Status: suitable candidate found
Discovery mode: read-only (no upstream build scripts executed)

## Candidate repository
- URL: https://github.com/tree-sitter/tree-sitter
- Exact commit SHA: dd909459af39a0dabdbbf3762626f5bbd10bd7bb (HEAD, depth-1 clone)
- Source inspected: yes (README.md, LICENSE, Cargo.toml, Cargo.lock, lib/, crates/, test/, docs/)
- Build scripts executed: no

## Relevant source modules
Core C library (lib/):
- lib/src/ — tree-sitter core: parser.c, lexer.c, cursor.c, language.c, alloc.c, array.c, pool.c, print.c, stack.c, substring.c, json_caller.c
- lib/include/tree_sitter.h — public C API header (parser, language, query, node, tree)
- lib/include/tree_sitter/api.h — API declarations

Rust crates (crates/):
- crates/cli/ — command-line interface
- crates/config/ — configuration
- crates/generate/ — grammar generator
- crates/highlight/ — highlighting
- crates/language/ — language management
- crates/loader/ — runtime language loading
- crates/tags/ — tags generation
- crates/xtask/ — automation tasks

Rust binding (lib/binding_rust/):
- lib/binding_rust/src/ — Rust bindings to tree-sitter C API (Parser, Tree, Node, Query, TreeCursor, Language)

test/:
- test/fixtures/ — grammar and parse fixtures

Languages supported via Tree-sitter grammars (external grammar repos, not part of this repo): Rust, Python, JavaScript, TypeScript, TSX, Go (per Kaldrax requirements; grammars are separate repositories loaded at runtime).

Tests:
- test/fixtures/ — parse fixtures
- crates/*/src/*.rs unit tests (standard Rust #[cfg(test)])
- No top-level test/ test runner beyond fixtures; crates have inline tests

## License
MIT License (LICENSE at repo root; Cargo.toml `license = "MIT"`)

## Dependency list
Workspace dependencies (Cargo.toml [workspace.dependencies]):
- anstyle 1.0.14, anyhow 1.0.102, bstr 1.12.1, cc 1.2.63, clap 4.5.58, clap_complete 4.6.3, clap_complete_nushell 4.5.10, ctor 0.6.3, dialoguer 0.12.0, dunce 1.0.5, etcetera 0.11.0, glob 0.3.3, hashbrown 0.17.1, heck 0.5.0, indexmap 2.13.0, indoc 2.0.7, libloading 0.9.0, log 0.4.30, memchr 2.8.1, once_cell 1.21.3, pretty_assertions 1.4.1, regex 1.12.3, regex-syntax 0.8.11, rustc-hash 2.1.1, schemars 1.2.1, semver 1.0.27, serde 1.0.228, serde_json 1.0.150, similar 2.7.0, streaming-iterator 0.1.9, tempfile 3.25.0, thiserror 2.0.18, tiny_http 0.12.0, topological-sort 0.2.2, walkdir 2.5.0
- tree-sitter 0.28.0 (path: ./lib) — the C core compiled via `cc` crate
- Build tools: cc, pkg-config (for C compilation when not using prebuilt)

Note: language grammars for Rust/Python/JS/TS/Go are separate repositories (e.g., tree-sitter-rust, tree-sitter-python) — not part of this repo, must be acquired separately.

## Compatibility assessment
- Platform: Windows native supported (CMakeLists.txt, build.zig, Cargo; `dunce` for Windows paths; CI cross-platform)
- Language: C core + Rust bindings + CLI. Fits Rust integration requirement; C core embeddable in any application.
- Runtime: in-process parsing library, no network, no credentials. Offline operation fully supported. Read-only analysis (parsing does not execute repo code).
- Clean-room / external-capability-first: tree-sitter is independently maintained (Max Brunsfeld et al.), not kaldrax.git. Interface is parser generator + incremental parsing library, not copied from kaldrax. MIT license permits reuse.
- Multi-language: parser generator supports any language via grammars; Kaldrax-required languages (Rust, Python, JS, TS, TSX, Go) require their grammar repos (external acquisitions).
- Dependency graph / impact / test selection: tree-sitter produces concrete syntax trees; graph construction, impact analysis, and test selection are Kaldrax-layer concerns built on top of the CST.
- Graph schema version 2, deterministic symbol IDs: Kaldrax-layer concerns (tree-sitter does not provide graph v2 schema or impact analysis out of the box).

Gap: tree-sitter is a parsing library, not a full repository-intelligence tool. Kaldrax `intelligence.inventory/graph/impact/select_tests` (file inventory, dependency graph with local/unresolved/external classification, change impact, relevant test selection, 50k-file/1MB limits, graph v2 schema) must be implemented as Kaldrax adapters using tree-sitter parsers + language grammars.

## Interface description (exposed APIs)
C API (tree_sitter.h):
- `ts_parser_new()` / `ts_parser_delete()` — create/destroy parser
- `ts_parser_set_language(parser, language)` — set language
- `ts_parser_parse(parser, old_tree, input)` — parse input into Tree
- `ts_tree_root_node(tree)` — get root node
- `ts_node_child(node, i)`, `ts_node_named_child(node, i)` — traverse tree
- `ts_node_type(node)`, `ts_node_symbol(node)` — node type/symbol
- `ts_node_start_byte(node)`, `ts_node_end_byte(node)` — byte range
- `ts_query_new(language, query_string)`, `ts_query_exec(query, node, matches)` — pattern queries
- `ts_language_version(language)` — language version

Rust binding (lib/binding_rust):
- `Parser`, `Tree`, `Node`, `TreeCursor`, `Query`, `Language` Rust wrappers

Mapping to Kaldrax `intelligence.*`: inventory → walk files + parse each with tree-sitter (language detected by extension); graph → build nodes/edges from CST symbol references; impact → traverse graph from change_set; select_tests → heuristic matching of changed symbols to test files (Kaldrax-layer).

## Test evidence (existing tests in candidate)
- test/fixtures/ — grammar/parse fixtures used by crates
- Inline `#[cfg(test)]` unit tests across crates (cli, config, generate, highlight, language, loader, tags)
- lib/binding_rust Rust tests for parser/node/query bindings
- No build executed during discovery.

No acceptance-level tests for the Kaldrax `intelligence.*` interface exist in tree-sitter (expected: that interface is Kaldrax-authored glue).

## Selection rationale
- Requirement: multi-language parsing (Rust, Python, JS, TS, TSX, Go), symbol indexing, dependency graphs, import resolution, change impact analysis, relevant test selection, read-only repo inspection.
- tree-sitter is the industry-standard incremental parsing library (used by GitHub, editors, IDEs), dependency-free C runtime embeddable anywhere, with Rust bindings.
- Provides CST + query API that Kaldrax builds graph/impact/test-selection on top of.
- MIT license (permissive). Windows-compatible. Offline/credential-free.

## Compliance with clean-room / external-capability-first constraints
- Independent upstream: yes (tree-sitter org), not kaldrax.git.
- No source copied from kaldrax.git: confirmed.
- Interface not copied from kaldrax: tree-sitter exposes parser/CST/query API; Kaldrax `intelligence.*` interface is Kaldrax-authored.
- License recorded: MIT.
- No build scripts executed: confirmed.
- Builds in isolated/network-disabled runner: C core compiled via `cc` crate (offline); Rust crates via cargo offline.

## Verdict: SUITABLE (with Kaldrax adapter layer + separate language grammar acquisitions)
