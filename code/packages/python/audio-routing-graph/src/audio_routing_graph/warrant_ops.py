"""Exact-domain integer validation and boundary operations matching
``code/specs/audio-routing-graph.warrant`` (``AUD08`` / ``VER04h``).

All seven operations execute strictly in checked unsigned 64-bit integer
domains (``[0, 2^64 - 1]``) with zero floating-point arithmetic, zero recursion,
and zero heap allocations beyond small result dataclasses.
"""

from __future__ import annotations

from dataclasses import dataclass

from audio_routing_graph.error import (
    MAX_AUTOMATION_POINTS,
    MAX_EDGES,
    MAX_LATENCY_SAMPLES,
    MAX_NODES,
    MAX_WORK_BUDGET,
    U64_MAX,
    RoutingError,
    validate_u64,
)


@dataclass(frozen=True, slots=True)
class NodeCount:
    """Validated total node count returned by ``validate_node_budget_u64``."""

    nodes: int

    def __post_init__(self) -> None:
        n = validate_u64("nodes", self.nodes)
        if n > MAX_NODES:
            raise RoutingError.limit_exceeded("MAX_NODES", n, MAX_NODES)


@dataclass(frozen=True, slots=True)
class EdgeCount:
    """Validated total edge count returned by ``validate_edge_budget_u64``."""

    edges: int

    def __post_init__(self) -> None:
        e = validate_u64("edges", self.edges)
        if e > MAX_EDGES:
            raise RoutingError.limit_exceeded("MAX_EDGES", e, MAX_EDGES)


@dataclass(frozen=True, slots=True)
class TopoStep:
    """Result of one Kahn topological relaxation step."""

    next_indegree: int
    next_rank: int

    def __post_init__(self) -> None:
        validate_u64("next_indegree", self.next_indegree)
        nr = validate_u64("next_rank", self.next_rank)
        if nr > MAX_NODES:
            raise RoutingError.limit_exceeded("MAX_NODES", nr, MAX_NODES)


@dataclass(frozen=True, slots=True)
class LatencySamples:
    """Validated cumulative latency sample count (``<= MAX_LATENCY_SAMPLES``)."""

    samples: int

    def __post_init__(self) -> None:
        s = validate_u64("samples", self.samples)
        if s > MAX_LATENCY_SAMPLES:
            raise RoutingError.limit_exceeded(
                "MAX_LATENCY_SAMPLES", s, MAX_LATENCY_SAMPLES
            )


@dataclass(frozen=True, slots=True)
class BranchCompensation:
    """Per-branch PDC alignment result returned by ``compute_branch_delay_u64``."""

    edge_arrival: int
    branch_delay: int

    def __post_init__(self) -> None:
        ea = validate_u64("edge_arrival", self.edge_arrival)
        bd = validate_u64("branch_delay", self.branch_delay)
        if ea > MAX_LATENCY_SAMPLES:
            raise RoutingError.limit_exceeded(
                "MAX_LATENCY_SAMPLES", ea, MAX_LATENCY_SAMPLES
            )
        if bd > MAX_LATENCY_SAMPLES:
            raise RoutingError.limit_exceeded(
                "MAX_LATENCY_SAMPLES", bd, MAX_LATENCY_SAMPLES
            )


@dataclass(frozen=True, slots=True)
class AutomationSpan:
    """Validated automation segment span and sample offset."""

    segment_len: int
    offset: int

    def __post_init__(self) -> None:
        seg = validate_u64("segment_len", self.segment_len)
        off = validate_u64("offset", self.offset)
        if seg == 0:
            raise RoutingError.zero_division("segment_len")
        if off > seg:
            raise RoutingError.out_of_bounds("offset exceeds segment_len")


@dataclass(frozen=True, slots=True)
class BudgetRemaining:
    """Remaining work units returned by ``validate_work_budget_u64``."""

    remaining: int

    def __post_init__(self) -> None:
        r = validate_u64("remaining", self.remaining)
        if r > MAX_WORK_BUDGET:
            raise RoutingError.limit_exceeded(
                "MAX_WORK_BUDGET", r, MAX_WORK_BUDGET
            )


def validate_node_budget_u64(
    current_nodes: int, delta_nodes: int
) -> NodeCount:
    """Validate adding ``delta_nodes`` to ``current_nodes`` (``<= MAX_NODES``)."""
    cur = validate_u64("current_nodes", current_nodes)
    delta = validate_u64("delta_nodes", delta_nodes)
    total = cur + delta
    if total > U64_MAX:
        raise RoutingError.arithmetic_overflow("node budget")
    if total > MAX_NODES:
        raise RoutingError.limit_exceeded("MAX_NODES", total, MAX_NODES)
    return NodeCount(nodes=total)


def validate_edge_budget_u64(
    current_edges: int, delta_edges: int
) -> EdgeCount:
    """Validate adding ``delta_edges`` to ``current_edges`` (``<= MAX_EDGES``)."""
    cur = validate_u64("current_edges", current_edges)
    delta = validate_u64("delta_edges", delta_edges)
    total = cur + delta
    if total > U64_MAX:
        raise RoutingError.arithmetic_overflow("edge budget")
    if total > MAX_EDGES:
        raise RoutingError.limit_exceeded("MAX_EDGES", total, MAX_EDGES)
    return EdgeCount(edges=total)


def validate_topo_step_u64(
    remaining_indegree: int, popped_rank: int, node_count: int
) -> TopoStep:
    """Validate one iterative Kahn topological sort step.

    Enforces ``1 <= node_count <= MAX_NODES``, ``remaining_indegree >= 1``,
    and ``popped_rank < node_count``.
    """
    rem_in = validate_u64("remaining_indegree", remaining_indegree)
    rank = validate_u64("popped_rank", popped_rank)
    nc = validate_u64("node_count", node_count)
    if nc == 0:
        raise RoutingError.invalid_parameter(
            "node_count", "node_count must be >= 1"
        )
    if nc > MAX_NODES:
        raise RoutingError.limit_exceeded("MAX_NODES", nc, MAX_NODES)
    if rem_in == 0:
        raise RoutingError.invalid_parameter(
            "remaining_indegree", "cannot decrement zero indegree"
        )
    if rank >= nc:
        raise RoutingError.out_of_bounds(
            "topological rank exceeds node_count"
        )
    return TopoStep(next_indegree=rem_in - 1, next_rank=rank + 1)


def advance_pdc_latency_u64(
    src_arrival: int, src_latency: int
) -> LatencySamples:
    """Compute ``src_arrival + src_latency`` bounded by ``MAX_LATENCY_SAMPLES``."""
    arr = validate_u64("src_arrival", src_arrival)
    lat = validate_u64("src_latency", src_latency)
    if arr > MAX_LATENCY_SAMPLES:
        raise RoutingError.limit_exceeded(
            "MAX_LATENCY_SAMPLES", arr, MAX_LATENCY_SAMPLES
        )
    if lat > MAX_LATENCY_SAMPLES:
        raise RoutingError.limit_exceeded(
            "MAX_LATENCY_SAMPLES", lat, MAX_LATENCY_SAMPLES
        )
    total = arr + lat
    if total > U64_MAX:
        raise RoutingError.arithmetic_overflow("pdc latency sum")
    if total > MAX_LATENCY_SAMPLES:
        raise RoutingError.limit_exceeded(
            "MAX_LATENCY_SAMPLES", total, MAX_LATENCY_SAMPLES
        )
    return LatencySamples(samples=total)


def compute_branch_delay_u64(
    target_arrival: int, src_arrival: int, src_latency: int
) -> BranchCompensation:
    """Compute ``edge_arrival`` and ``branch_delay = target - edge_arrival``."""
    tgt = validate_u64("target_arrival", target_arrival)
    arr = validate_u64("src_arrival", src_arrival)
    lat = validate_u64("src_latency", src_latency)
    if tgt > MAX_LATENCY_SAMPLES:
        raise RoutingError.limit_exceeded(
            "MAX_LATENCY_SAMPLES", tgt, MAX_LATENCY_SAMPLES
        )
    edge_arrival = advance_pdc_latency_u64(arr, lat).samples
    if edge_arrival > tgt:
        raise RoutingError.out_of_bounds(
            "edge_arrival exceeds target_arrival"
        )
    return BranchCompensation(
        edge_arrival=edge_arrival,
        branch_delay=tgt - edge_arrival,
    )


def validate_automation_segment_u64(
    start_sample: int, end_sample: int, eval_sample: int, point_count: int
) -> AutomationSpan:
    """Validate automation point budget and segment containment."""
    start = validate_u64("start_sample", start_sample)
    end = validate_u64("end_sample", end_sample)
    ev = validate_u64("eval_sample", eval_sample)
    pts = validate_u64("point_count", point_count)
    if pts == 0:
        raise RoutingError.invalid_parameter(
            "point_count", "point_count must be >= 1"
        )
    if pts > MAX_AUTOMATION_POINTS:
        raise RoutingError.limit_exceeded(
            "MAX_AUTOMATION_POINTS", pts, MAX_AUTOMATION_POINTS
        )
    if start > end:
        raise RoutingError.invalid_parameter(
            "start_sample", "start_sample exceeds end_sample"
        )
    if start == end:
        raise RoutingError.zero_division("segment_len")
    if ev < start or ev > end:
        raise RoutingError.out_of_bounds(
            "eval_sample outside automation segment"
        )
    return AutomationSpan(segment_len=end - start, offset=ev - start)


def validate_work_budget_u64(
    remaining: int, requested: int
) -> BudgetRemaining:
    """Validate and deduct ``requested`` units from ``remaining``."""
    rem = validate_u64("remaining", remaining)
    req = validate_u64("requested", requested)
    if rem > MAX_WORK_BUDGET:
        raise RoutingError.limit_exceeded(
            "MAX_WORK_BUDGET", rem, MAX_WORK_BUDGET
        )
    if req > rem:
        raise RoutingError.work_budget_exhausted(req, rem)
    return BudgetRemaining(remaining=rem - req)
