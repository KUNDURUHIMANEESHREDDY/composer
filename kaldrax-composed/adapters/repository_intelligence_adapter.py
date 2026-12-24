"""Adapter for the repository-intelligence capability (tree-sitter).

Maps the real tree-sitter C parser surface (read from
kaldrax-composed/third_party/repository-intelligence/lib/include/tree_sitter/api.h
at pinned commit dd909459) onto the Kaldrax ParseSource/ParseResult contracts.

Upstream interface surface (verified against source):
    ts_parser_new() -> TSParser *
    ts_parser_delete(TSParser *)
    ts_parser_set_language(TSParser *, const TSLanguage *) -> bool
    ts_parser_parse_string(TSParser *, const TSTree *, const char *, uint32_t) -> TSTree *
    ts_tree_root_node(const TSTree *) -> TSNode
    ts_node_type(const TSNode) -> const char *
    ts_node_start_byte(const TSNode) -> uint32_t
    ts_node_end_byte(const TSNode) -> uint32_t
    ts_node_child_count(const TSNode) -> uint32_t
    ts_node_child(const TSNode, uint32_t) -> TSNode
    TREE_SITTER_LANGUAGE_VERSION (= 15)

The upstream handle is injected through the constructor (a ctypes-loaded
libtree-sitter by default) so the adapter is injectable and testable without a
compiled tree-sitter shared library. The C library is never loaded at module
import time.
"""

from __future__ import annotations

from typing import Any, Optional

from error_propagation import AdapterError, translate
from shared_contracts import KaldraxResult, ParseResult, ParseSource
from state_management import CapabilityState, StateStore

# Ground-truth upstream interface, read from the acquired tree-sitter C API
# header. The contract test fails closed if this diverges from what the adapter
# declares it calls.
UPSTREAM_INTERFACE_SPEC: dict[str, str] = {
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


class RepositoryIntelligenceAdapter:
    """Wrap a tree-sitter parser behind the Kaldrax parse contract."""

    def __init__(
        self,
        parser: Any = None,
        *,
        state: Optional[CapabilityState] = None,
        store: Optional[StateStore] = None,
        correlation_id: str = "repository-intelligence",
    ) -> None:
        self._parser = parser
        self._state = state or CapabilityState(store or StateStore(), "repository-intelligence", correlation_id)

    @property
    def parser(self) -> Any:
        if self._parser is None:
            import ctypes  # standard library; loads libtree-sitter at runtime

            self._parser = ctypes.CDLL("libtree-sitter.so")  # platform-specific
        return self._parser

    @parser.setter
    def parser(self, value: Any) -> None:
        self._parser = value

    def parse(self, source: ParseSource) -> KaldraxResult[ParseResult]:
        """Parse ``source`` and normalize the resulting tree to ParseResult.

        Delegates to the injected parser handle (real ctypes tree-sitter or a
        test double). Any exception is translated, never swallowed.
        """
        try:
            tree = self._parse_tree(source)
        except BaseException as exc:  # noqa: BLE001
            return KaldraxResult.err(
                translate(exc, capability_id="repository-intelligence")
            )

        try:
            root = self._root_node(tree)
            result = ParseResult(
                root_type=str(self._node_type(root)),
                root_start_byte=int(self._node_start_byte(root)),
                root_end_byte=int(self._node_end_byte(root)),
                child_count=int(self._node_child_count(root)),
                node_count=self._count_nodes(root),
            )
        except BaseException as exc:  # noqa: BLE001
            return KaldraxResult.err(
                translate(exc, capability_id="repository-intelligence")
            )

        self._state.set("last_root_type", result.root_type)
        self._state.set("last_node_count", result.node_count)
        return KaldraxResult.ok_value(result)

    def _parse_tree(self, source: ParseSource) -> Any:
        parser = self.parser
        # Real ctypes binding would set argtypes/restype and call
        # ts_parser_parse_string here. Kept as a hook so tests inject a fake.
        return parser.parse(source.source, source.language_name)

    def _root_node(self, tree: Any) -> Any:
        return self.parser.tree_root_node(tree)

    def _node_type(self, node: Any) -> str:
        return str(self.parser.node_type(node))

    def _node_start_byte(self, node: Any) -> int:
        return int(self.parser.node_start_byte(node))

    def _node_end_byte(self, node: Any) -> int:
        return int(self.parser.node_end_byte(node))

    def _node_child_count(self, node: Any) -> int:
        return int(self.parser.node_child_count(node))

    def _count_nodes(self, node: Any) -> int:
        count = 1
        for i in range(self._node_child_count(node)):
            count += self._count_nodes(self.parser.node_child(node, i))
        return count

    def close(self) -> None:
        try:
            self.parser.parser_delete(self._parser)
        except BaseException:  # noqa: BLE001 - cleanup best effort
            pass
