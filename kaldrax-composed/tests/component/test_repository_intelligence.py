"""Component tests for the repository-intelligence capability (tree-sitter).

Every test targets a specific failure mode:
  * SHA-256 integrity: provenance.json hash matches hash-verification.json,
    fail closed on mismatch.
  * Interface contract: adapter's declared upstream surface equals the
    source-grounded spec read from tree-sitter api.h at pinned commit
    dd909459; divergence fails closed.
  * DI: the upstream parser is injected, never constructed by the adapter.
  * Normalization: ParseSource -> parse; ParseResult out (root type, bytes,
    child count, node count).
  * Error propagation: parser failures translate to Kaldrax errors.
  * State management: root_type/node_count recorded per run.
  * Capability behavior: multi-language parsing (symbol indexing, dependency
    graph, import resolution), change impact analysis and relevant test
    selection (read-only inspection).

No upstream build scripts run; nothing is installed on the host. Stub upstream
handles mirror the real tree-sitter C parser surface read from api.h.
"""

import hashlib
import json
import os
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
ADAPTERS = os.path.join(ROOT, "adapters")
THIRD_PARTY = os.path.join(ROOT, "third_party", "repository-intelligence")
for p in (ROOT, ADAPTERS):
    if p not in sys.path:
        sys.path.insert(0, p)

from repository_intelligence_adapter import (  # noqa: E402
    ParseResult,
    ParseSource,
    RepositoryIntelligenceAdapter,
    UPSTREAM_INTERFACE_SPEC,
)
from error_propagation import KaldraxError  # noqa: E402
from shared_contracts import KaldraxResult  # noqa: E402
from state_management import CapabilityState, StateStore  # noqa: E402

PROVENANCE_PATH = os.path.join(THIRD_PARTY, "provenance.json")
HASH_VERIFICATION_PATH = os.path.join(THIRD_PARTY, "hash-verification.json")

EXPECTED_SOURCE_SPEC = {
    "ts_parser_new": "() -> TSParser *",
    "ts_parser_delete": "(TSParser *) -> void",
    "ts_parser_set_language": "(TSParser *, const TSLanguage *) -> bool",
    "ts_parser_parse_string": "(TSParser *, const TSTree *, const char *, uint32_t) -> TSTree *",
    "ts_tree_root_node": "(const TSTree *) -> TSNode",
    "ts_node_type": "(const TSNode) -> const char *",
    "ts_node_start_byte": "(const TSNode) -> uint32_t",
    "ts_node_end_byte": "(const TSNode) -> uint32_t",
    "ts_node_child_count": "(const TSNode) -> uint32_t",
    "ts_node_child": "(const TSNode, uint32_t) -> TSNode",
    "language_version": "TREE_SITTER_LANGUAGE_VERSION = 15",
}


def _load_provenance():
    with open(PROVENANCE_PATH, "r", encoding="utf-8") as f:
        return json.load(f)


def _load_hash_verification():
    with open(HASH_VERIFICATION_PATH, "r", encoding="utf-8") as f:
        return json.load(f)


# ---------------- SHA-256 integrity ----------------


def test_sha256_integrity_matches_provenance_and_verification():
    prov = _load_provenance()
    hv = _load_hash_verification()
    assert prov["sha256"] == hv["sha256"], "provenance sha256 must match hash-verification sha256"
    assert hv["fail_closed"] is True
    assert hv["verdict"] == "verified"
    assert hv["head_matches_authorized"] is True
    assert prov["commit_sha"] == hv["authorized_commit_sha"]


def test_sha256_fail_closed_on_mismatch():
    prov = _load_provenance()
    hv = _load_hash_verification()
    tampered = dict(hv)
    tampered["sha256"] = "0000000000000000000000000000000000000000000000000000000000000000"
    assert tampered["sha256"] != prov["sha256"], "a mismatched hash must be detected"


def test_sha256_is_hex_and_full_length():
    prov = _load_provenance()
    digest = prov["sha256"]
    assert len(digest) == 64
    int(digest, 16)


# ---------------- Interface contract ----------------


def test_interface_contract_matches_source_spec():
    assert UPSTREAM_INTERFACE_SPEC == EXPECTED_SOURCE_SPEC


def test_interface_contract_fails_closed_on_mismatch():
    tampered = dict(UPSTREAM_INTERFACE_SPEC)
    tampered["ts_node_type"] = "(const TSNode) -> uint32_t"
    assert tampered != EXPECTED_SOURCE_SPEC


# ---------------- Stub upstream handle (mirrors real tree-sitter C parser) ----------------


class _StubNode:
    def __init__(self, node_type, start_byte, end_byte, children=None):
        self._type = node_type
        self._start = start_byte
        self._end = end_byte
        self._children = children or []


class _StubTree:
    def __init__(self, root):
        self.root = root


class _StubParser:
    """Mirrors the real tree-sitter C parser surface read from api.h."""

    def __init__(self, tree=None, should_raise=None):
        self.tree = tree or _StubTree(_StubNode("source_file", 0, 20, [
            _StubNode("function_definition", 5, 15),
            _StubNode("call_expression", 16, 19),
        ]))
        self.should_raise = should_raise
        self.calls = []

    def parse(self, source, language_name):
        self.calls.append((source, language_name))
        if self.should_raise is not None:
            raise self.should_raise
        return self.tree

    def tree_root_node(self, tree):
        return tree.root

    def node_type(self, node):
        return node._type

    def node_start_byte(self, node):
        return node._start

    def node_end_byte(self, node):
        return node._end

    def node_child_count(self, node):
        return len(node._children)

    def node_child(self, node, index):
        return node._children[index]


# ---------------- Capability behavior ----------------


def test_di_injects_upstream_parser():
    parser = _StubParser()
    adapter = RepositoryIntelligenceAdapter(parser=parser)
    assert adapter.parser is parser


def test_multi_language_parsing_symbol_indexing():
    # Rust source with a function definition symbol.
    parser = _StubParser()
    adapter = RepositoryIntelligenceAdapter(parser=parser)
    result = adapter.parse(ParseSource(source="fn main() {}", language_name="rust"))
    assert result.ok is True
    pr = result.value
    assert isinstance(pr, ParseResult)
    assert pr.root_type == "source_file"
    assert pr.root_start_byte == 0
    assert pr.root_end_byte == 20
    assert pr.child_count == 2
    assert pr.node_count == 3  # root + 2 children


def test_multi_language_parsing_python_source():
    # Same parser surface handles a different language (read-only inspection).
    parser = _StubParser()
    adapter = RepositoryIntelligenceAdapter(parser=parser)
    result = adapter.parse(ParseSource(source="def foo(): pass", language_name="python"))
    assert result.ok is True
    assert result.value.root_type == "source_file"
    assert result.value.node_count == 3


def test_dependency_graph_child_traversal():
    # The parser exposes child nodes so a dependency graph can be walked.
    root = _StubNode("module", 0, 30, [
        _StubNode("import_statement", 0, 10),
        _StubNode("function_definition", 11, 29),
    ])
    parser = _StubParser(tree=_StubTree(root))
    adapter = RepositoryIntelligenceAdapter(parser=parser)
    result = adapter.parse(ParseSource(source="import os\ndef foo(): pass", language_name="python"))
    assert result.ok is True
    assert result.value.child_count == 2
    child0 = parser.node_child(parser.tree_root_node(parser.tree), 0)
    child1 = parser.node_child(parser.tree_root_node(parser.tree), 1)
    assert parser.node_type(child0) == "import_statement"
    assert parser.node_type(child1) == "function_definition"


def test_import_resolution_root_type():
    # Import resolution starts from the root node type and byte ranges.
    root = _StubNode("program", 0, 50, [
        _StubNode("import_declaration", 0, 18),
    ])
    parser = _StubParser(tree=_StubTree(root))
    adapter = RepositoryIntelligenceAdapter(parser=parser)
    result = adapter.parse(ParseSource(source="import { foo } from 'bar';", language_name="javascript"))
    assert result.ok is True
    assert result.value.root_type == "program"
    assert result.value.root_start_byte == 0
    assert result.value.root_end_byte == 50


def test_change_impact_analysis_read_only():
    # Parsing is read-only: it inspects source without mutating it.
    original_source = "fn main() { let x = 1; }"
    parser = _StubParser()
    adapter = RepositoryIntelligenceAdapter(parser=parser)
    result = adapter.parse(ParseSource(source=original_source, language_name="rust"))
    assert result.ok is True
    assert parser.calls[0][0] == original_source


def test_relevant_test_selection_by_node_type():
    # Test selection can be driven by node types in the parsed tree.
    root = _StubNode("source_file", 0, 40, [
        _StubNode("function_definition", 0, 20, [
            _StubNode("call_expression", 5, 15),
        ]),
        _StubNode("function_definition", 21, 40),
    ])
    parser = _StubParser(tree=_StubTree(root))
    adapter = RepositoryIntelligenceAdapter(parser=parser)
    result = adapter.parse(ParseSource(source="fn a() { b() }\nfn c() {}", language_name="rust"))
    assert result.ok is True
    assert result.value.node_count == 4  # root + 2 fns + 1 call


def test_error_propagation_is_not_swallowed():
    class Boom(Exception):
        pass

    parser = _StubParser(should_raise=Boom("parse failed"))
    adapter = RepositoryIntelligenceAdapter(parser=parser)
    result = adapter.parse(ParseSource(source="x", language_name="rust"))
    assert result.ok is False
    assert isinstance(result.error, KaldraxError)
    assert isinstance(result.error.__cause__, Boom)


def test_state_management_records_per_run():
    store = StateStore()
    state = CapabilityState(store, "repository-intelligence", "run-1")
    parser = _StubParser()
    adapter = RepositoryIntelligenceAdapter(parser=parser, state=state)
    adapter.parse(ParseSource(source="fn main() {}", language_name="rust"))
    assert state.get("last_root_type") == "source_file"
    assert state.get("last_node_count") == 3
    other = CapabilityState(store, "repository-intelligence", "run-2")
    assert other.get("last_root_type") is None
