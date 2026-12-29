"""An opt-in synchronized owner for the mutable DT00 graph.

The sequential :class:`graph.Graph` stays deliberately small and
unsynchronized. This owner adds one lock around its private graph and offers a
detached ``snapshot()`` for algorithms and longer reads. Node IDs and
properties are intentionally restricted to immutable built-in values so no
caller-defined Python code can run inside the lock.
"""

from __future__ import annotations

from threading import Lock
from typing import Self, cast

from graph.graph import Graph, GraphRepr, PropertyBag, PropertyValue

_PROPERTY_VALUE_TYPES = (str, int, float, bool, type(None))
_WEIGHT_TYPES = (int, float)


def _check_node(node: object) -> str:
    """Require the exact string key type used by this concurrent profile."""
    if type(node) is not str:
        raise TypeError("concurrent graph node IDs must be exact str values")
    return node


def _check_key(key: object) -> str:
    """Reject str subclasses so dictionary calls stay inside built-in code."""
    if type(key) is not str:
        raise TypeError("concurrent graph property keys must be exact str values")
    return key


def _check_property_value(value: object) -> PropertyValue:
    """Restrict metadata to immutable built-in scalar values."""
    if type(value) not in _PROPERTY_VALUE_TYPES:
        raise TypeError(
            "concurrent graph property values must be exact immutable scalars"
        )
    return cast(PropertyValue, value)


def _copy_property_bag(properties: PropertyBag | None) -> PropertyBag | None:
    """Copy and validate a plain input dict before acquiring the graph lock."""
    if properties is None:
        return None
    if type(properties) is not dict:
        raise TypeError("concurrent graph property bags must be exact dict values")

    # Exact dicts, str keys, and immutable values ensure this copy invokes no
    # caller-defined Mapping, key, or value callbacks.
    copied = dict.copy(properties)
    for key, value in copied.items():
        _check_key(key)
        _check_property_value(value)
    return copied


def _check_weight(weight: object) -> int | float:
    """Require the built-in numeric types without changing their value."""
    if type(weight) not in _WEIGHT_TYPES:
        raise ValueError("edge weight must be numeric")
    return cast(int | float, weight)


class ConcurrentGraph:
    """A synchronized owner around one private :class:`graph.Graph`.

    Each one-step method is serialized by one non-reentrant lock. The owner
    supports exact string node IDs and plain scalar property bags. Run graph
    algorithms against the detached Graph returned by ``snapshot()`` rather
    than interleaving separately locked reads from this live owner.
    """

    def __init__(self, repr: GraphRepr = GraphRepr.ADJACENCY_LIST) -> None:
        if type(repr) is not GraphRepr:
            raise TypeError("repr must be a GraphRepr value")
        self._repr = repr
        self._graph: Graph[str] = Graph(repr=repr)
        self._lock = Lock()

    @property
    def repr(self) -> GraphRepr:
        """Return the immutable backing representation."""
        return self._repr

    def __copy__(self) -> Self:
        """Copying the handle preserves the single shared owner and lock."""
        return self

    def __deepcopy__(self, memo: dict[int, object]) -> Self:
        """Do not duplicate mutable owner state or its synchronization lock."""
        del memo
        raise TypeError("ConcurrentGraph cannot be deep-copied")

    # ------------------------------------------------------------------
    # Node operations
    # ------------------------------------------------------------------

    def add_node(self, node: str, properties: PropertyBag | None = None) -> None:
        """Add or update one node and its copied scalar properties atomically."""
        safe_node = _check_node(node)
        safe_properties = _copy_property_bag(properties)
        with self._lock:
            self._graph.add_node(safe_node, safe_properties)

    def remove_node(self, node: str) -> None:
        """Remove a node and all incident edges as one operation."""
        safe_node = _check_node(node)
        with self._lock:
            self._graph.remove_node(safe_node)

    def has_node(self, node: str) -> bool:
        """Read one node-membership result under the owner lock."""
        safe_node = _check_node(node)
        with self._lock:
            return self._graph.has_node(safe_node)

    def nodes(self) -> frozenset[str]:
        """Return the sequential graph's immutable node collection."""
        with self._lock:
            return self._graph.nodes()

    # ------------------------------------------------------------------
    # Edge operations
    # ------------------------------------------------------------------

    def add_edge(
        self,
        u: str,
        v: str,
        weight: int | float = 1.0,
        properties: PropertyBag | None = None,
    ) -> None:
        """Insert the edge, endpoints, and copied metadata in one section."""
        safe_u = _check_node(u)
        safe_v = _check_node(v)
        safe_weight = _check_weight(weight)
        safe_properties = _copy_property_bag(properties)
        with self._lock:
            self._graph.add_edge(safe_u, safe_v, safe_weight, safe_properties)

    def remove_edge(self, u: str, v: str) -> None:
        """Remove one undirected edge atomically."""
        safe_u = _check_node(u)
        safe_v = _check_node(v)
        with self._lock:
            self._graph.remove_edge(safe_u, safe_v)

    def has_edge(self, u: str, v: str) -> bool:
        """Read one edge-membership result under the owner lock."""
        safe_u = _check_node(u)
        safe_v = _check_node(v)
        with self._lock:
            return self._graph.has_edge(safe_u, safe_v)

    def edge_weight(self, u: str, v: str) -> float:
        """Read one edge weight using the sequential API's errors."""
        safe_u = _check_node(u)
        safe_v = _check_node(v)
        with self._lock:
            return self._graph.edge_weight(safe_u, safe_v)

    def edges(self) -> frozenset[tuple[str, str, float]]:
        """Return the sequential API's detached immutable edge collection."""
        with self._lock:
            return self._graph.edges()

    def neighbors(self, node: str) -> frozenset[str]:
        """Read one immutable neighbor set under the owner lock."""
        safe_node = _check_node(node)
        with self._lock:
            return self._graph.neighbors(safe_node)

    def neighbors_weighted(self, node: str) -> dict[str, float]:
        """Read one detached weighted-neighbor map under the owner lock."""
        safe_node = _check_node(node)
        with self._lock:
            return self._graph.neighbors_weighted(safe_node)

    def degree(self, node: str) -> int:
        """Read the ordinary graph's neighbor count under the owner lock."""
        safe_node = _check_node(node)
        with self._lock:
            return self._graph.degree(safe_node)

    # ------------------------------------------------------------------
    # Scalar property operations
    # ------------------------------------------------------------------

    def graph_properties(self) -> PropertyBag:
        with self._lock:
            return self._graph.graph_properties()

    def set_graph_property(self, key: str, value: PropertyValue) -> None:
        safe_key = _check_key(key)
        safe_value = _check_property_value(value)
        with self._lock:
            self._graph.set_graph_property(safe_key, safe_value)

    def remove_graph_property(self, key: str) -> None:
        safe_key = _check_key(key)
        with self._lock:
            self._graph.remove_graph_property(safe_key)

    def node_properties(self, node: str) -> PropertyBag:
        safe_node = _check_node(node)
        with self._lock:
            return self._graph.node_properties(safe_node)

    def set_node_property(self, node: str, key: str, value: PropertyValue) -> None:
        safe_node = _check_node(node)
        safe_key = _check_key(key)
        safe_value = _check_property_value(value)
        with self._lock:
            self._graph.set_node_property(safe_node, safe_key, safe_value)

    def remove_node_property(self, node: str, key: str) -> None:
        safe_node = _check_node(node)
        safe_key = _check_key(key)
        with self._lock:
            self._graph.remove_node_property(safe_node, safe_key)

    def edge_properties(self, u: str, v: str) -> PropertyBag:
        safe_u = _check_node(u)
        safe_v = _check_node(v)
        with self._lock:
            return self._graph.edge_properties(safe_u, safe_v)

    def set_edge_property(self, u: str, v: str, key: str, value: PropertyValue) -> None:
        safe_u = _check_node(u)
        safe_v = _check_node(v)
        safe_key = _check_key(key)
        safe_value = _check_property_value(value)
        if safe_key == "weight" and type(safe_value) not in _WEIGHT_TYPES:
            raise ValueError("edge property 'weight' must be numeric")
        with self._lock:
            # Sequential Graph performs its existing float conversion here.
            # Inputs are exact built-ins, so no caller code runs under the lock.
            self._graph.set_edge_property(safe_u, safe_v, safe_key, safe_value)

    def remove_edge_property(self, u: str, v: str, key: str) -> None:
        safe_u = _check_node(u)
        safe_v = _check_node(v)
        safe_key = _check_key(key)
        with self._lock:
            self._graph.remove_edge_property(safe_u, safe_v, safe_key)

    # ------------------------------------------------------------------
    # Detached snapshots
    # ------------------------------------------------------------------

    def snapshot(self) -> Graph[str]:
        """Copy exact backing state, then release the lock before caller work."""
        with self._lock:
            source = self._graph
            clone: Graph[str] = Graph(repr=self._repr)
            clone._graph_properties = dict(source._graph_properties)
            clone._node_properties = {
                node: dict(properties)
                for node, properties in source._node_properties.items()
            }
            clone._edge_properties = {
                edge: dict(properties)
                for edge, properties in source._edge_properties.items()
            }

            if self._repr is GraphRepr.ADJACENCY_LIST:
                clone._adj = {
                    node: dict(neighbours) for node, neighbours in source._adj.items()
                }
            else:
                clone._node_list = source._node_list.copy()
                clone._node_idx = dict(source._node_idx)
                clone._matrix = [row.copy() for row in source._matrix]
                clone._present = [row.copy() for row in source._present]
            return clone
