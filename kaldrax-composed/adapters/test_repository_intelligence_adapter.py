"""Contract tests for the repository-intelligence (tree-sitter) adapter.

Failure modes covered:
  * DI: upstream parser injected, never constructed by the adapter.
  * Normalization: ParseSource -> parse; ParseResult out (root type, bytes,
    child count, node count).
  * Error propagation: parser failures translate to Kaldrax errors.
  * State management: root_type/node_count recorded per run.
  * Interface contract: declared upstream surface == source-grounded spec
    (fail closed).
"""

from repository_intelligence_adapter import (
    ParseResult,
    ParseSource,
    RepositoryIntelligenceAdapter,
    UPSTREAM_INTERFACE_SPEC,
)
from error_propagation import KaldraxError
from state_management import CapabilityState, StateStore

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


class _StubNode:
    def __init__(self, node_type, start_byte, end_byte, children=None):
        self._type = node_type
        self._start = start_byte
        self._end = end_byte
        self._children = children or []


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


class _StubTree:
    def __init__(self, root):
        self.root = root


def test_di_injects_upstream_parser():
    parser = _StubParser()
    adapter = RepositoryIntelligenceAdapter(parser=parser)
    assert adapter.parser is parser


def test_normalizes_parse_source_to_parse_result():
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
    # node count = root + 2 children = 3
    assert pr.node_count == 3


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


def test_interface_contract_matches_source_spec():
    assert UPSTREAM_INTERFACE_SPEC == EXPECTED_SOURCE_SPEC
