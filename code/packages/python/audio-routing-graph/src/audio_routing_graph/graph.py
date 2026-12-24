"""General DAG Audio/MIDI/Sidechain routing graph, deterministic iterative
Kahn topological sort, and exact longest-path PDC solver (``AUD08``).

.. code-block:: text

    Node u (own_latency L(u))
      ├── Audio/Midi/Sidechain edge (u -> v) ──► branch_delay = A(v) - (A(u) + L(u))
      └── Sink node s (out_degree == 0)      ──► sink_delay   = L_graph - (A(s) + L(s))

Structural Zero-CVE Guarantees:
- **Zero recursion (CWE-674)**: Cycle checking (``add_edge``), topological
  sorting (``compile``), and longest-path PDC propagation are 100% iterative.
- **Zero ``O(N^2)`` full-graph clones**: Incremental edits validate bounds and
  reachability in-place without cloning existing node/edge payloads.
- **Deterministic Kahn tie-breaking**: Zero-indegree nodes are popped from a
  ``heapq`` min-heap keyed by ``(NodeId.value, idx)``, so topological order is
  uniquely determined by ascending ``NodeId``.
- **Transactional atomicity & ``WorkBudget``**: Every mutation validates
  bounds, port compatibility, and acyclicity before mutating graph state,
  while spent ``WorkBudget`` units are permanently deducted even on error.
"""

from __future__ import annotations

import heapq
from collections.abc import Sequence
from dataclasses import dataclass
from enum import Enum

from audio_routing_graph.budget import WorkBudget, resolve_work_budget
from audio_routing_graph.error import (
    MAX_EDGES,
    MAX_LATENCY_SAMPLES,
    MAX_NODES,
    MAX_PORTS_PER_NODE,
    U32_MAX,
    U64_MAX,
    AllocTracker,
    RoutingError,
    validate_channel_count,
    validate_int_no_bool,
    validate_label,
    validate_sequence_bounds,
    validate_u32,
    validate_u64,
)
from audio_routing_graph.warrant_ops import (
    advance_pdc_latency_u64,
    compute_branch_delay_u64,
    validate_edge_budget_u64,
    validate_node_budget_u64,
    validate_topo_step_u64,
)

_NODE_RECORD_BASE_BYTES: int = 64
_PORT_SPEC_BASE_BYTES: int = 32
_EDGE_SPEC_BYTES: int = 64


class PortKind(Enum):
    """Signal type carried by a node port or routing edge."""

    Audio = "Audio"
    Midi = "Midi"
    Sidechain = "Sidechain"


class PortDirection(Enum):
    """Direction of a port on a routing node."""

    Input = "Input"
    Output = "Output"


@dataclass(frozen=True, slots=True, order=True)
class NodeId:
    """Stable unsigned 32-bit identifier of a node inside ``RoutingGraph``."""

    value: int

    def __post_init__(self) -> None:
        validate_u32("node_id", self.value)


@dataclass(frozen=True, slots=True, order=True)
class PortId:
    """Zero-based unsigned 32-bit port index within a node's port table."""

    value: int

    def __post_init__(self) -> None:
        validate_u32("port_id", self.value)


@dataclass(frozen=True, slots=True, order=True)
class EdgeId:
    """Stable unsigned 64-bit identifier of a directed edge in ``RoutingGraph``."""

    value: int

    def __post_init__(self) -> None:
        validate_u64("edge_id", self.value)


@dataclass(frozen=True, slots=True)
class PortSpec:
    """Port declaration on a routing node."""

    name: str
    kind: PortKind
    direction: PortDirection
    channels: int

    def __post_init__(self) -> None:
        validate_label("port.name", self.name)
        if not isinstance(self.kind, PortKind):
            raise RoutingError.invalid_parameter(
                "port.kind",
                f"expected PortKind, got {type(self.kind).__name__}",
            )
        if not isinstance(self.direction, PortDirection):
            raise RoutingError.invalid_parameter(
                "port.direction",
                f"expected PortDirection, got {type(self.direction).__name__}",
            )
        validate_channel_count(self.channels)

    @classmethod
    def new(
        cls,
        name: str,
        kind: PortKind,
        direction: PortDirection,
        channels: int,
    ) -> PortSpec:
        """Construct and validate a ``PortSpec``."""
        return cls(name=name, kind=kind, direction=direction, channels=channels)

    @classmethod
    def audio_in(cls, name: str, channels: int) -> PortSpec:
        """Convenience constructor for an audio input port."""
        return cls(
            name=name,
            kind=PortKind.Audio,
            direction=PortDirection.Input,
            channels=channels,
        )

    @classmethod
    def audio_out(cls, name: str, channels: int) -> PortSpec:
        """Convenience constructor for an audio output port."""
        return cls(
            name=name,
            kind=PortKind.Audio,
            direction=PortDirection.Output,
            channels=channels,
        )

    @classmethod
    def midi_in(cls, name: str) -> PortSpec:
        """Convenience constructor for a 1-channel MIDI input port."""
        return cls(
            name=name,
            kind=PortKind.Midi,
            direction=PortDirection.Input,
            channels=1,
        )

    @classmethod
    def midi_out(cls, name: str) -> PortSpec:
        """Convenience constructor for a 1-channel MIDI output port."""
        return cls(
            name=name,
            kind=PortKind.Midi,
            direction=PortDirection.Output,
            channels=1,
        )

    @classmethod
    def sidechain_in(cls, name: str, channels: int) -> PortSpec:
        """Convenience constructor for a sidechain input port."""
        return cls(
            name=name,
            kind=PortKind.Sidechain,
            direction=PortDirection.Input,
            channels=channels,
        )

    @classmethod
    def sidechain_out(cls, name: str, channels: int) -> PortSpec:
        """Convenience constructor for a sidechain output port."""
        return cls(
            name=name,
            kind=PortKind.Sidechain,
            direction=PortDirection.Output,
            channels=channels,
        )


@dataclass(frozen=True, slots=True)
class NodeSpec:
    """Specification used to insert a node into ``RoutingGraph``."""

    label: str
    latency_samples: int
    ports: tuple[PortSpec, ...]

    def __post_init__(self) -> None:
        validate_label("node.label", self.label)
        lat = validate_u64("latency_samples", self.latency_samples)
        if lat > MAX_LATENCY_SAMPLES:
            raise RoutingError.limit_exceeded(
                "MAX_LATENCY_SAMPLES", lat, MAX_LATENCY_SAMPLES
            )
        ports_seq = validate_sequence_bounds(
            self.ports,
            "ports",
            MAX_PORTS_PER_NODE,
            "MAX_PORTS_PER_NODE",
        )
        validated: list[PortSpec] = []
        for idx, port in enumerate(ports_seq):
            if not isinstance(port, PortSpec):
                raise RoutingError.invalid_parameter(
                    f"ports[{idx}]",
                    f"expected PortSpec, got {type(port).__name__}",
                )
            validated.append(
                PortSpec(
                    name=port.name,
                    kind=port.kind,
                    direction=port.direction,
                    channels=port.channels,
                )
            )
        object.__setattr__(self, "ports", tuple(validated))

    @classmethod
    def new(
        cls,
        label: str,
        latency_samples: int,
        ports: Sequence[PortSpec],
    ) -> NodeSpec:
        """Construct and validate a ``NodeSpec``."""
        return cls(
            label=label,
            latency_samples=latency_samples,
            ports=ports,  # type: ignore[arg-type]
        )


@dataclass(frozen=True, slots=True)
class EdgeSpec:
    """Validated directed edge stored in ``RoutingGraph``."""

    id: EdgeId
    src_node: NodeId
    src_port: PortId
    dst_node: NodeId
    dst_port: PortId
    kind: PortKind

    def __post_init__(self) -> None:
        if not isinstance(self.id, EdgeId):
            raise RoutingError.invalid_parameter(
                "id", f"expected EdgeId, got {type(self.id).__name__}"
            )
        if not isinstance(self.src_node, NodeId):
            raise RoutingError.invalid_parameter(
                "src_node",
                f"expected NodeId, got {type(self.src_node).__name__}",
            )
        if not isinstance(self.src_port, PortId):
            raise RoutingError.invalid_parameter(
                "src_port",
                f"expected PortId, got {type(self.src_port).__name__}",
            )
        if not isinstance(self.dst_node, NodeId):
            raise RoutingError.invalid_parameter(
                "dst_node",
                f"expected NodeId, got {type(self.dst_node).__name__}",
            )
        if not isinstance(self.dst_port, PortId):
            raise RoutingError.invalid_parameter(
                "dst_port",
                f"expected PortId, got {type(self.dst_port).__name__}",
            )
        if not isinstance(self.kind, PortKind):
            raise RoutingError.invalid_parameter(
                "kind", f"expected PortKind, got {type(self.kind).__name__}"
            )


class NodeRecord:
    """Stored node record exposed via read-only accessors."""

    __slots__ = (
        "_id",
        "_label",
        "_latency_samples",
        "_ports",
        "_outgoing_edges",
        "_incoming_edges",
        "_alloc_bytes",
    )

    def __init__(
        self,
        node_id: NodeId,
        label: str,
        latency_samples: int,
        ports: tuple[PortSpec, ...],
        alloc_bytes: int,
    ) -> None:
        self._id = node_id
        self._label = label
        self._latency_samples = latency_samples
        self._ports = ports
        self._outgoing_edges: list[int] = []
        self._incoming_edges: list[int] = []
        self._alloc_bytes = alloc_bytes

    @property
    def id(self) -> NodeId:
        """Stable node identifier."""
        return self._id

    @property
    def label(self) -> str:
        """Human-readable node label."""
        return self._label

    @property
    def latency_samples(self) -> int:
        """Intrinsic processing latency of this node in samples."""
        return self._latency_samples

    @property
    def ports(self) -> tuple[PortSpec, ...]:
        """Declared input and output ports."""
        return self._ports


@dataclass(frozen=True, slots=True)
class PdcNodeLatency:
    """Computed PDC latency record for one node in a compiled ``RoutingPlan``."""

    node_id: NodeId
    topo_rank: int
    own_latency_samples: int
    arrival_latency_samples: int
    output_latency_samples: int
    sink_delay_samples: int
    is_sink: bool

    def __post_init__(self) -> None:
        if not isinstance(self.node_id, NodeId):
            raise RoutingError.invalid_parameter(
                "node_id",
                f"expected NodeId, got {type(self.node_id).__name__}",
            )
        rank = validate_int_no_bool("topo_rank", self.topo_rank)
        if rank < 0 or rank >= MAX_NODES:
            raise RoutingError.out_of_bounds("topo_rank out of bounds")
        for fname, fval in (
            ("own_latency_samples", self.own_latency_samples),
            ("arrival_latency_samples", self.arrival_latency_samples),
            ("output_latency_samples", self.output_latency_samples),
            ("sink_delay_samples", self.sink_delay_samples),
        ):
            v = validate_u64(fname, fval)
            if v > MAX_LATENCY_SAMPLES:
                raise RoutingError.limit_exceeded(
                    "MAX_LATENCY_SAMPLES", v, MAX_LATENCY_SAMPLES
                )
        if not isinstance(self.is_sink, bool):
            raise RoutingError.invalid_parameter(
                "is_sink",
                f"expected bool, got {type(self.is_sink).__name__}",
            )


@dataclass(frozen=True, slots=True)
class PdcEdgeDelay:
    """Computed PDC delay-line compensation for one edge in ``RoutingPlan``."""

    edge_id: EdgeId
    src_node: NodeId
    dst_node: NodeId
    kind: PortKind
    edge_arrival_samples: int
    target_arrival_samples: int
    branch_delay_samples: int

    def __post_init__(self) -> None:
        if not isinstance(self.edge_id, EdgeId):
            raise RoutingError.invalid_parameter(
                "edge_id",
                f"expected EdgeId, got {type(self.edge_id).__name__}",
            )
        if not isinstance(self.src_node, NodeId):
            raise RoutingError.invalid_parameter(
                "src_node",
                f"expected NodeId, got {type(self.src_node).__name__}",
            )
        if not isinstance(self.dst_node, NodeId):
            raise RoutingError.invalid_parameter(
                "dst_node",
                f"expected NodeId, got {type(self.dst_node).__name__}",
            )
        if not isinstance(self.kind, PortKind):
            raise RoutingError.invalid_parameter(
                "kind", f"expected PortKind, got {type(self.kind).__name__}"
            )
        for fname, fval in (
            ("edge_arrival_samples", self.edge_arrival_samples),
            ("target_arrival_samples", self.target_arrival_samples),
            ("branch_delay_samples", self.branch_delay_samples),
        ):
            v = validate_u64(fname, fval)
            if v > MAX_LATENCY_SAMPLES:
                raise RoutingError.limit_exceeded(
                    "MAX_LATENCY_SAMPLES", v, MAX_LATENCY_SAMPLES
                )


@dataclass(frozen=True, slots=True)
class RoutingPlan:
    """Compiled deterministic topological order and exact PDC solution."""

    topo_order: tuple[NodeId, ...]
    total_latency_samples: int
    node_latencies: tuple[PdcNodeLatency, ...]
    edge_delays: tuple[PdcEdgeDelay, ...]

    def __post_init__(self) -> None:
        topo_seq = validate_sequence_bounds(
            self.topo_order, "topo_order", MAX_NODES, "MAX_NODES"
        )
        topo_clean: list[NodeId] = []
        for idx, nid in enumerate(topo_seq):
            if not isinstance(nid, NodeId):
                raise RoutingError.invalid_parameter(
                    f"topo_order[{idx}]",
                    f"expected NodeId, got {type(nid).__name__}",
                )
            topo_clean.append(nid)

        tot_lat = validate_u64(
            "total_latency_samples", self.total_latency_samples
        )
        if tot_lat > MAX_LATENCY_SAMPLES:
            raise RoutingError.limit_exceeded(
                "MAX_LATENCY_SAMPLES", tot_lat, MAX_LATENCY_SAMPLES
            )

        nl_seq = validate_sequence_bounds(
            self.node_latencies, "node_latencies", MAX_NODES, "MAX_NODES"
        )
        nl_clean: list[PdcNodeLatency] = []
        for idx, nl in enumerate(nl_seq):
            if not isinstance(nl, PdcNodeLatency):
                raise RoutingError.invalid_parameter(
                    f"node_latencies[{idx}]",
                    f"expected PdcNodeLatency, got {type(nl).__name__}",
                )
            nl_clean.append(nl)

        ed_seq = validate_sequence_bounds(
            self.edge_delays, "edge_delays", MAX_EDGES, "MAX_EDGES"
        )
        ed_clean: list[PdcEdgeDelay] = []
        for idx, ed in enumerate(ed_seq):
            if not isinstance(ed, PdcEdgeDelay):
                raise RoutingError.invalid_parameter(
                    f"edge_delays[{idx}]",
                    f"expected PdcEdgeDelay, got {type(ed).__name__}",
                )
            ed_clean.append(ed)

        object.__setattr__(self, "topo_order", tuple(topo_clean))
        object.__setattr__(self, "node_latencies", tuple(nl_clean))
        object.__setattr__(self, "edge_delays", tuple(ed_clean))

    def node_latency(self, node_id: NodeId) -> PdcNodeLatency | None:
        """Look up the compiled ``PdcNodeLatency`` for ``node_id``."""
        if not isinstance(node_id, NodeId):
            raise RoutingError.invalid_parameter(
                "node_id", f"expected NodeId, got {type(node_id).__name__}"
            )
        for nl in self.node_latencies:
            if nl.node_id == node_id:
                return nl
        return None

    def edge_delay(self, edge_id: EdgeId) -> PdcEdgeDelay | None:
        """Look up the compiled ``PdcEdgeDelay`` for ``edge_id``."""
        if not isinstance(edge_id, EdgeId):
            raise RoutingError.invalid_parameter(
                "edge_id", f"expected EdgeId, got {type(edge_id).__name__}"
            )
        for ed in self.edge_delays:
            if ed.edge_id == edge_id:
                return ed
        return None


def _validate_port_connection(src: PortSpec, dst: PortSpec) -> PortKind:
    if src.direction != PortDirection.Output:
        raise RoutingError.port_mismatch(
            f"source port `{src.name}` must be an Output port"
        )
    if dst.direction != PortDirection.Input:
        raise RoutingError.port_mismatch(
            f"destination port `{dst.name}` must be an Input port"
        )
    if src.kind == PortKind.Audio and dst.kind == PortKind.Audio:
        kind = PortKind.Audio
    elif src.kind == PortKind.Midi and dst.kind == PortKind.Midi:
        kind = PortKind.Midi
    elif (
        src.kind in (PortKind.Sidechain, PortKind.Audio)
        and dst.kind == PortKind.Sidechain
    ):
        kind = PortKind.Sidechain
    else:
        raise RoutingError.port_mismatch(
            f"incompatible port kinds: {src.kind.value} -> {dst.kind.value}"
        )
    if src.channels != dst.channels:
        raise RoutingError.port_mismatch(
            f"channel count mismatch: src `{src.name}` has {src.channels}, "
            f"dst `{dst.name}` has {dst.channels}"
        )
    return kind


class RoutingGraph:
    """Headless Audio/MIDI/Sidechain DAG routing graph.

    Supports incremental validation, iterative cycle rejection, atomic
    node/edge removal, deterministic min-``NodeId`` Kahn topological sorting,
    and exact longest-path PDC compilation.
    """

    def __init__(self) -> None:
        self._nodes: list[NodeRecord] = []
        self._edges: list[EdgeSpec] = []
        self._next_node_id: int = 0
        self._next_edge_id: int = 0
        self._alloc: AllocTracker = AllocTracker()
        self._dirty: bool = False
        self._cached_plan: RoutingPlan | None = None

    def node_count(self) -> int:
        """Active node count (``<= MAX_NODES``)."""
        return len(self._nodes)

    def edge_count(self) -> int:
        """Active edge count (``<= MAX_EDGES``)."""
        return len(self._edges)

    def allocated_bytes(self) -> int:
        """Cumulative tracked allocation bytes across nodes, ports, & edges."""
        return self._alloc.allocated_bytes()

    def is_dirty(self) -> bool:
        """Whether the graph changed since the last successful ``compile``."""
        return self._dirty

    def cached_plan(self) -> RoutingPlan | None:
        """Most recently compiled ``RoutingPlan``, if clean and available."""
        return None if self._dirty else self._cached_plan

    def node(self, node_id: NodeId) -> NodeRecord | None:
        """Look up a node by ``NodeId`` via binary search (``O(log N)``)."""
        if not isinstance(node_id, NodeId):
            raise RoutingError.invalid_parameter(
                "node_id", f"expected NodeId, got {type(node_id).__name__}"
            )
        idx = self._node_index(node_id)
        return self._nodes[idx] if idx is not None else None

    def edges(self) -> tuple[EdgeSpec, ...]:
        """Read-only snapshot of active edges."""
        return tuple(self._edges)

    def edge(self, edge_id: EdgeId) -> EdgeSpec | None:
        """Look up an edge by ``EdgeId``."""
        if not isinstance(edge_id, EdgeId):
            raise RoutingError.invalid_parameter(
                "edge_id", f"expected EdgeId, got {type(edge_id).__name__}"
            )
        for e in self._edges:
            if e.id == edge_id:
                return e
        return None

    def _node_index(self, node_id: NodeId) -> int | None:
        target = node_id.value
        lo = 0
        hi = len(self._nodes)
        while lo < hi:
            mid = (lo + hi) // 2
            mid_val = self._nodes[mid].id.value
            if mid_val == target:
                return mid
            if mid_val < target:
                lo = mid + 1
            else:
                hi = mid
        return None

    def add_node(
        self, spec: NodeSpec, budget: WorkBudget | None = None
    ) -> NodeId:
        """Insert a validated node without cloning existing nodes or edges."""
        b = resolve_work_budget(budget)
        if not isinstance(spec, NodeSpec):
            raise RoutingError.invalid_parameter(
                "spec", f"expected NodeSpec, got {type(spec).__name__}"
            )
        validate_node_budget_u64(len(self._nodes), 1)
        validated = NodeSpec(spec.label, spec.latency_samples, spec.ports)
        work_units = max(len(validated.ports), 1)
        b.check_available(work_units)

        node_id_raw = self._next_node_id
        if node_id_raw > U32_MAX:
            raise RoutingError.arithmetic_overflow("next_node_id")
        next_id = node_id_raw + 1

        port_bytes = 0
        for p in validated.ports:
            port_bytes += _PORT_SPEC_BASE_BYTES + len(p.name.encode("utf-8"))
        node_bytes = (
            _NODE_RECORD_BASE_BYTES
            + len(validated.label.encode("utf-8"))
            + port_bytes
        )
        self._alloc.reserve(node_bytes)
        b.charge(work_units)

        nid = NodeId(node_id_raw)
        self._next_node_id = next_id
        self._nodes.append(
            NodeRecord(
                node_id=nid,
                label=validated.label,
                latency_samples=validated.latency_samples,
                ports=validated.ports,
                alloc_bytes=node_bytes,
            )
        )
        self._dirty = True
        self._cached_plan = None
        return nid

    def set_node_latency(self, node_id: NodeId, latency_samples: int) -> None:
        """Update a node's intrinsic processing latency atomically."""
        if not isinstance(node_id, NodeId):
            raise RoutingError.invalid_parameter(
                "node_id", f"expected NodeId, got {type(node_id).__name__}"
            )
        lat = validate_u64("latency_samples", latency_samples)
        if lat > MAX_LATENCY_SAMPLES:
            raise RoutingError.limit_exceeded(
                "MAX_LATENCY_SAMPLES", lat, MAX_LATENCY_SAMPLES
            )
        idx = self._node_index(node_id)
        if idx is None:
            raise RoutingError.not_found("node", node_id.value)
        self._nodes[idx]._latency_samples = lat
        self._dirty = True
        self._cached_plan = None

    def add_edge(
        self,
        src_node: NodeId,
        src_port: PortId,
        dst_node: NodeId,
        dst_port: PortId,
        budget: WorkBudget | None = None,
    ) -> EdgeId:
        """Add a typed directed edge ``(src_node:src_port -> dst_node:dst_port)``.

        Performs upfront budget checks, port compatibility checks, duplicate
        edge detection, and iterative reachability cycle checks before
        mutating graph state.
        """
        b = resolve_work_budget(budget)
        if not isinstance(src_node, NodeId):
            raise RoutingError.invalid_parameter(
                "src_node", f"expected NodeId, got {type(src_node).__name__}"
            )
        if not isinstance(src_port, PortId):
            raise RoutingError.invalid_parameter(
                "src_port", f"expected PortId, got {type(src_port).__name__}"
            )
        if not isinstance(dst_node, NodeId):
            raise RoutingError.invalid_parameter(
                "dst_node", f"expected NodeId, got {type(dst_node).__name__}"
            )
        if not isinstance(dst_port, PortId):
            raise RoutingError.invalid_parameter(
                "dst_port", f"expected PortId, got {type(dst_port).__name__}"
            )

        validate_edge_budget_u64(len(self._edges), 1)
        b.check_available(1)

        src_idx = self._node_index(src_node)
        if src_idx is None:
            raise RoutingError.not_found("node", src_node.value)
        dst_idx = self._node_index(dst_node)
        if dst_idx is None:
            raise RoutingError.not_found("node", dst_node.value)

        src_ports = self._nodes[src_idx].ports
        if src_port.value >= len(src_ports):
            raise RoutingError.not_found("port", src_port.value)
        dst_ports = self._nodes[dst_idx].ports
        if dst_port.value >= len(dst_ports):
            raise RoutingError.not_found("port", dst_port.value)

        edge_kind = _validate_port_connection(
            src_ports[src_port.value], dst_ports[dst_port.value]
        )

        if src_node == dst_node:
            b.charge(1)
            raise RoutingError.cycle_detected(src_node.value, dst_node.value)

        for e_idx in self._nodes[src_idx]._outgoing_edges:
            b.charge(1)
            e = self._edges[e_idx]
            if (
                e.src_port == src_port
                and e.dst_node == dst_node
                and e.dst_port == dst_port
            ):
                raise RoutingError.duplicate_edge(
                    src_node.value,
                    src_port.value,
                    dst_node.value,
                    dst_port.value,
                )

        if self._is_reachable_iterative(dst_idx, src_idx, b):
            raise RoutingError.cycle_detected(src_node.value, dst_node.value)

        edge_id_raw = self._next_edge_id
        if edge_id_raw > U64_MAX:
            raise RoutingError.arithmetic_overflow("next_edge_id")
        next_edge_id = edge_id_raw + 1

        self._alloc.reserve(_EDGE_SPEC_BYTES)
        edge_idx = len(self._edges)
        eid = EdgeId(edge_id_raw)
        self._next_edge_id = next_edge_id
        self._edges.append(
            EdgeSpec(
                id=eid,
                src_node=src_node,
                src_port=src_port,
                dst_node=dst_node,
                dst_port=dst_port,
                kind=edge_kind,
            )
        )
        self._nodes[src_idx]._outgoing_edges.append(edge_idx)
        self._nodes[dst_idx]._incoming_edges.append(edge_idx)
        self._dirty = True
        self._cached_plan = None
        return eid

    def remove_edge(
        self, edge_id: EdgeId, budget: WorkBudget | None = None
    ) -> None:
        """Remove a directed edge atomically, charging scan & repair work."""
        b = resolve_work_budget(budget)
        if not isinstance(edge_id, EdgeId):
            raise RoutingError.invalid_parameter(
                "edge_id", f"expected EdgeId, got {type(edge_id).__name__}"
            )
        b.check_available(1)
        found_pos: int | None = None
        for idx, e in enumerate(self._edges):
            b.charge(1)
            if e.id == edge_id:
                found_pos = idx
                break
        if found_pos is None:
            raise RoutingError.not_found("edge", edge_id.value)

        repair_work = max(self._edge_removal_repair_cost(found_pos), 1)
        b.check_available(repair_work)
        b.charge(repair_work)
        self._remove_edge_at_index(found_pos)
        self._dirty = True
        self._cached_plan = None

    def remove_node(
        self, node_id: NodeId, budget: WorkBudget | None = None
    ) -> None:
        """Remove a node and all incident edges atomically.

        Computes and charges the full incident-edge and node removal work
        upfront before mutating ``_edges``, ``_nodes``, or ``_dirty``.
        """
        b = resolve_work_budget(budget)
        if not isinstance(node_id, NodeId):
            raise RoutingError.invalid_parameter(
                "node_id", f"expected NodeId, got {type(node_id).__name__}"
            )
        b.check_available(1)
        b.charge(1)
        idx = self._node_index(node_id)
        if idx is None:
            raise RoutingError.not_found("node", node_id.value)

        incident_set = set(self._nodes[idx]._outgoing_edges)
        incident_set.update(self._nodes[idx]._incoming_edges)
        incident = sorted(incident_set, reverse=True)

        mutation_work = len(self._nodes) - idx
        for e_idx in incident:
            mutation_work += 1 + self._edge_removal_repair_cost(e_idx)
        if mutation_work > U64_MAX:
            raise RoutingError.arithmetic_overflow("remove_node work cost")

        b.check_available(mutation_work)
        b.charge(mutation_work)

        for e_idx in incident:
            self._remove_edge_at_index(e_idx)

        removed = self._nodes.pop(idx)
        self._alloc.release(removed._alloc_bytes)
        self._dirty = True
        self._cached_plan = None

    def _edge_removal_repair_cost(self, edge_idx: int) -> int:
        edge = self._edges[edge_idx]
        cost = 0
        src_idx = self._node_index(edge.src_node)
        if src_idx is not None:
            cost += len(self._nodes[src_idx]._outgoing_edges)
        dst_idx = self._node_index(edge.dst_node)
        if dst_idx is not None:
            cost += len(self._nodes[dst_idx]._incoming_edges)
        last_idx = max(0, len(self._edges) - 1)
        if edge_idx < last_idx:
            moved = self._edges[last_idx]
            m_src = self._node_index(moved.src_node)
            if m_src is not None:
                cost += len(self._nodes[m_src]._outgoing_edges)
            m_dst = self._node_index(moved.dst_node)
            if m_dst is not None:
                cost += len(self._nodes[m_dst]._incoming_edges)
        return cost

    def _remove_edge_at_index(self, edge_idx: int) -> None:
        last_idx = len(self._edges) - 1
        if edge_idx == last_idx:
            removed = self._edges.pop()
        else:
            removed = self._edges[edge_idx]
            self._edges[edge_idx] = self._edges.pop()

        src_idx = self._node_index(removed.src_node)
        if src_idx is not None:
            self._nodes[src_idx]._outgoing_edges = [
                i for i in self._nodes[src_idx]._outgoing_edges if i != edge_idx
            ]
        dst_idx = self._node_index(removed.dst_node)
        if dst_idx is not None:
            self._nodes[dst_idx]._incoming_edges = [
                i for i in self._nodes[dst_idx]._incoming_edges if i != edge_idx
            ]

        if edge_idx < len(self._edges):
            old_idx = len(self._edges)
            moved = self._edges[edge_idx]
            m_src = self._node_index(moved.src_node)
            if m_src is not None:
                out_list = self._nodes[m_src]._outgoing_edges
                for pos, slot in enumerate(out_list):
                    if slot == old_idx:
                        out_list[pos] = edge_idx
            m_dst = self._node_index(moved.dst_node)
            if m_dst is not None:
                in_list = self._nodes[m_dst]._incoming_edges
                for pos, slot in enumerate(in_list):
                    if slot == old_idx:
                        in_list[pos] = edge_idx

        self._alloc.release(_EDGE_SPEC_BYTES)

    def _is_reachable_iterative(
        self, start_idx: int, goal_idx: int, budget: WorkBudget
    ) -> bool:
        n = len(self._nodes)
        visited = [False] * n
        stack: list[int] = [start_idx]
        visited[start_idx] = True

        while stack:
            cur_idx = stack.pop()
            budget.charge(1)
            if cur_idx == goal_idx:
                return True
            for e_idx in self._nodes[cur_idx]._outgoing_edges:
                budget.charge(1)
                next_node = self._edges[e_idx].dst_node
                next_idx = self._node_index(next_node)
                if next_idx is None:
                    raise RoutingError.not_found("node", next_node.value)
                if next_idx == goal_idx:
                    return True
                if not visited[next_idx]:
                    visited[next_idx] = True
                    stack.append(next_idx)
        return False

    def compile(self, budget: WorkBudget | None = None) -> RoutingPlan:
        """Compile deterministic iterative Kahn order and exact PDC solution.

        Returns the cached ``RoutingPlan`` in ``O(1)`` when clean; when dirty,
        checks upfront ``WorkBudget``, runs iterative Kahn's algorithm with
        ``heapq`` min-``NodeId`` tie-breaking, solves longest-path latencies,
        and caches the result.
        """
        b = resolve_work_budget(budget)
        if not self._dirty and self._cached_plan is not None:
            b.charge(1)
            return self._cached_plan

        n = len(self._nodes)
        m = len(self._edges)
        needed = max(3 * n + 2 * m, 1)
        if needed > U64_MAX:
            raise RoutingError.arithmetic_overflow("compile work cost")
        b.check_available(needed)

        if n == 0:
            b.charge(1)
            plan = RoutingPlan(
                topo_order=(),
                total_latency_samples=0,
                node_latencies=(),
                edge_delays=(),
            )
            self._cached_plan = plan
            self._dirty = False
            return plan

        indegree: list[int] = []
        heap: list[tuple[int, int]] = []
        for idx, node in enumerate(self._nodes):
            deg = len(node._incoming_edges)
            indegree.append(deg)
            if deg == 0:
                heapq.heappush(heap, (node.id.value, idx))

        topo_order: list[NodeId] = []
        topo_indices: list[int] = []
        rank_of_idx: list[int] = [0] * n
        arrival_of_idx: list[int] = [0] * n

        rank = 0
        while heap:
            _, u_idx = heapq.heappop(heap)
            b.charge(1)
            u_node = self._nodes[u_idx]
            u_output_lat = advance_pdc_latency_u64(
                arrival_of_idx[u_idx], u_node.latency_samples
            ).samples

            rank_of_idx[u_idx] = rank
            topo_order.append(u_node.id)
            topo_indices.append(u_idx)

            for e_idx in u_node._outgoing_edges:
                b.charge(1)
                edge = self._edges[e_idx]
                v_idx = self._node_index(edge.dst_node)
                if v_idx is None:
                    raise RoutingError.not_found("node", edge.dst_node.value)

                if u_output_lat > arrival_of_idx[v_idx]:
                    arrival_of_idx[v_idx] = u_output_lat

                step = validate_topo_step_u64(indegree[v_idx], rank, n)
                indegree[v_idx] = step.next_indegree
                if step.next_indegree == 0:
                    heapq.heappush(heap, (self._nodes[v_idx].id.value, v_idx))

            rank += 1

        if len(topo_order) != n:
            raise RoutingError.cycle_detected(0, 0)

        output_of_idx: list[int] = [0] * n
        total_latency_samples = 0
        for u_idx in topo_indices:
            b.charge(1)
            out_lat = advance_pdc_latency_u64(
                arrival_of_idx[u_idx], self._nodes[u_idx].latency_samples
            ).samples
            output_of_idx[u_idx] = out_lat
            if out_lat > total_latency_samples:
                total_latency_samples = out_lat

        node_latencies: list[PdcNodeLatency] = []
        for u_idx in topo_indices:
            b.charge(1)
            node = self._nodes[u_idx]
            is_sink = len(node._outgoing_edges) == 0
            if is_sink:
                if total_latency_samples < output_of_idx[u_idx]:
                    raise RoutingError.arithmetic_overflow(
                        "sink delay subtraction"
                    )
                sink_delay = total_latency_samples - output_of_idx[u_idx]
            else:
                sink_delay = 0
            node_latencies.append(
                PdcNodeLatency(
                    node_id=node.id,
                    topo_rank=rank_of_idx[u_idx],
                    own_latency_samples=node.latency_samples,
                    arrival_latency_samples=arrival_of_idx[u_idx],
                    output_latency_samples=output_of_idx[u_idx],
                    sink_delay_samples=sink_delay,
                    is_sink=is_sink,
                )
            )

        edge_delays: list[PdcEdgeDelay] = []
        for edge in self._edges:
            b.charge(1)
            src_idx = self._node_index(edge.src_node)
            if src_idx is None:
                raise RoutingError.not_found("node", edge.src_node.value)
            dst_idx = self._node_index(edge.dst_node)
            if dst_idx is None:
                raise RoutingError.not_found("node", edge.dst_node.value)
            comp = compute_branch_delay_u64(
                arrival_of_idx[dst_idx],
                arrival_of_idx[src_idx],
                self._nodes[src_idx].latency_samples,
            )
            edge_delays.append(
                PdcEdgeDelay(
                    edge_id=edge.id,
                    src_node=edge.src_node,
                    dst_node=edge.dst_node,
                    kind=edge.kind,
                    edge_arrival_samples=comp.edge_arrival,
                    target_arrival_samples=arrival_of_idx[dst_idx],
                    branch_delay_samples=comp.branch_delay,
                )
            )

        plan = RoutingPlan(
            topo_order=tuple(topo_order),
            total_latency_samples=total_latency_samples,
            node_latencies=tuple(node_latencies),
            edge_delays=tuple(edge_delays),
        )
        self._cached_plan = plan
        self._dirty = False
        return plan
