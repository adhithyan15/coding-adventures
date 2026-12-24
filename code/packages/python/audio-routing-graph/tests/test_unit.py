"""Unit tests for audio-routing-graph (AUD08)."""

from __future__ import annotations

import math

from _harness import raises, register_module_tests
from coding_adventures_test_bootstrap import Suite, run_main

from audio_routing_graph import (
    MAX_ALLOC_BYTES,
    MAX_AUTOMATION_POINTS,
    MAX_EDGES,
    MAX_LATENCY_SAMPLES,
    MAX_NODES,
    MAX_WORK_BUDGET,
    SUBNORMAL_THRESHOLD,
    AllocTracker,
    AutomationCurve,
    AutomationLane,
    AutomationPoint,
    AutomationSpan,
    BranchCompensation,
    BudgetRemaining,
    DelayLine,
    DryWetAligner,
    DryWetAlignment,
    EdgeCount,
    EdgeId,
    EdgeSpec,
    LatencySamples,
    NodeCount,
    NodeId,
    NodeSpec,
    PdcEdgeDelay,
    PdcNodeLatency,
    PortDirection,
    PortId,
    PortKind,
    PortSpec,
    RoutingError,
    RoutingGraph,
    RoutingPlan,
    TopoStep,
    WorkBudget,
    advance_pdc_latency_u64,
    canonicalize_f64,
    checked_alloc_bytes,
    compute_branch_delay_u64,
    compute_delay_buffer_frames,
    compute_dry_wet_alignment,
    flush_ftz_f64,
    interpolate_segment,
    resolve_work_budget,
    validate_automation_segment_u64,
    validate_edge_budget_u64,
    validate_node_budget_u64,
    validate_topo_step_u64,
    validate_work_budget_u64,
)


def test_diamond_dag_kahn_tie_break_and_pdc_alignment() -> None:
    g = RoutingGraph()
    budget = WorkBudget.default_max()

    src = g.add_node(
        NodeSpec.new("src", 0, [PortSpec.audio_out("out", 2)]),
        budget,
    )
    slow = g.add_node(
        NodeSpec.new(
            "slow",
            512,
            [PortSpec.audio_in("in", 2), PortSpec.audio_out("out", 2)],
        ),
        budget,
    )
    fast = g.add_node(
        NodeSpec.new(
            "fast",
            64,
            [PortSpec.audio_in("in", 2), PortSpec.audio_out("out", 2)],
        ),
        budget,
    )
    master = g.add_node(
        NodeSpec.new(
            "master",
            128,
            [PortSpec.audio_in("in_a", 2), PortSpec.audio_in("in_b", 2)],
        ),
        budget,
    )

    e_src_slow = g.add_edge(src, PortId(0), slow, PortId(0), budget)
    e_src_fast = g.add_edge(src, PortId(0), fast, PortId(0), budget)
    e_slow_master = g.add_edge(slow, PortId(1), master, PortId(0), budget)
    e_fast_master = g.add_edge(fast, PortId(1), master, PortId(1), budget)

    assert g.is_dirty()
    assert g.cached_plan() is None
    assert g.node_count() == 4
    assert g.edge_count() == 4
    assert g.allocated_bytes() > 0
    assert len(g.edges()) == 4
    assert g.node(src) is not None
    assert g.node(src).label == "src"  # type: ignore[union-attr]
    assert g.node(NodeId(999)) is None
    assert g.edge(EdgeId(999)) is None

    plan = g.compile(budget)
    assert not g.is_dirty()
    assert g.cached_plan() == plan
    assert plan.topo_order == (src, slow, fast, master)
    assert plan.total_latency_samples == 640

    master_lat = plan.node_latency(master)
    assert master_lat is not None
    assert master_lat.arrival_latency_samples == 512
    assert master_lat.output_latency_samples == 640
    assert master_lat.is_sink
    assert master_lat.sink_delay_samples == 0
    assert plan.node_latency(NodeId(999)) is None
    assert plan.edge_delay(EdgeId(999)) is None

    assert plan.edge_delay(e_src_slow).branch_delay_samples == 0  # type: ignore[union-attr]
    assert plan.edge_delay(e_src_fast).branch_delay_samples == 0  # type: ignore[union-attr]
    assert plan.edge_delay(e_slow_master).branch_delay_samples == 0  # type: ignore[union-attr]
    assert plan.edge_delay(e_fast_master).branch_delay_samples == 448  # type: ignore[union-attr]

    # Clean compile returns cached plan in O(1) charging 1 unit.
    clean_budget = WorkBudget.new(10)
    plan2 = g.compile(clean_budget)
    assert plan2 == plan
    assert clean_budget.spent() == 1


def test_empty_graph_and_latency_mutations() -> None:
    g = RoutingGraph()
    plan = g.compile()
    assert plan.topo_order == ()
    assert plan.total_latency_samples == 0
    assert plan.node_latencies == ()
    assert plan.edge_delays == ()

    n0 = g.add_node(
        NodeSpec.new("n0", 10, [PortSpec.sidechain_out("sc", 1)])
    )
    n1 = g.add_node(
        NodeSpec.new("n1", 20, [PortSpec.sidechain_in("sc", 1)])
    )
    e0 = g.add_edge(n0, PortId(0), n1, PortId(0))
    assert g.edge(e0).kind == PortKind.Sidechain  # type: ignore[union-attr]

    g.set_node_latency(n0, 100)
    assert g.is_dirty()
    plan2 = g.compile()
    assert plan2.total_latency_samples == 120

    g.remove_edge(e0)
    assert g.edge_count() == 0
    plan3 = g.compile()
    assert plan3.total_latency_samples == 100

    g.remove_node(n0)
    assert g.node_count() == 1
    assert g.compile().total_latency_samples == 20


def test_delay_line_and_dry_wet_aligner_roundtrip() -> None:
    budget = WorkBudget.default_max()
    assert compute_delay_buffer_frames(128, 256) == 384
    align = compute_dry_wet_alignment(0, 3)
    assert align == DryWetAlignment(3, 0, 3)

    aligner = DryWetAligner.new(2, 0, 3)
    assert aligner.alignment() == align

    dry_l = [1.0, 2.0, 3.0, 4.0, 5.0]
    dry_r = [-1.0, -2.0, -3.0, -4.0, -5.0]
    wet_l = [0.5] * 5
    wet_r = [-0.5] * 5
    out_l = [0.0] * 5
    out_r = [0.0] * 5
    aligner.mix_blocks(
        [dry_l, dry_r], [wet_l, wet_r], 0.5, [out_l, out_r], budget
    )
    assert out_l == [0.25, 0.25, 0.25, 0.75, 1.25]
    assert out_r == [-0.25, -0.25, -0.25, -0.75, -1.25]

    aligner.reset()
    aligner.mix_blocks(
        [[], []], [[], []], 0.5, [[], []], budget
    )

    # Zero-delay pass-through DelayLine with FTZ canonicalization.
    passthrough = DelayLine.new(1, 0)
    assert passthrough.allocated_bytes() == 0
    out_pt = [0.0, 0.0, 0.0]
    passthrough.process_block(
        [[-0.0, 0.5 * SUBNORMAL_THRESHOLD, 0.25]], [out_pt], budget
    )
    assert math.copysign(1.0, out_pt[0]) > 0.0 and out_pt[0] == 0.0
    assert out_pt[1] == 0.0
    assert out_pt[2] == 0.25
    passthrough.process_block([[]], [[]], budget)

    # Tracked DelayLine and DryWetAligner allocation accounting.
    alloc = AllocTracker()
    assert alloc.remaining_bytes() == MAX_ALLOC_BYTES
    dl = DelayLine.new_tracked(2, 4, alloc)
    assert dl.channels() == 2
    assert dl.delay_samples() == 4
    assert dl.allocated_bytes() == 64
    assert alloc.allocated_bytes() == 64
    dl.reset()
    dl.release_tracked(alloc)
    assert alloc.allocated_bytes() == 0

    tracked_aligner = DryWetAligner.new_tracked(2, 1, 5, alloc)
    assert alloc.allocated_bytes() == 2 * 4 * 8
    assert tracked_aligner.alignment().dry_delay_samples == 4


def test_automation_curves_and_lane_evaluation() -> None:
    budget = WorkBudget.default_max()

    # Curve constructors and evaluation
    assert interpolate_segment(2.0, 10.0, 0.5, AutomationCurve.Step) == 2.0
    assert interpolate_segment(2.0, 10.0, 1.0, AutomationCurve.step()) == 2.0
    assert interpolate_segment(2.0, 10.0, 0.5, AutomationCurve.Linear) == 6.0
    assert interpolate_segment(2.0, 10.0, 0.0, AutomationCurve.linear()) == 2.0
    assert interpolate_segment(2.0, 10.0, 1.0, AutomationCurve.Linear) == 10.0

    exp_near_zero = interpolate_segment(
        0.0, 10.0, 0.3, AutomationCurve.exponential(1.0e-8)
    )
    assert abs(exp_near_zero - 3.0) < 1e-9

    exp_pos = interpolate_segment(
        0.0, 10.0, 0.5, AutomationCurve.Exponential(4.0)
    )
    assert 0.0 < exp_pos < 5.0

    exp_neg = interpolate_segment(
        0.0, 10.0, 0.5, AutomationCurve.Exponential(-30.0)
    )
    assert 5.0 < exp_neg <= 10.0

    log_near_zero = interpolate_segment(
        0.0, 10.0, 0.3, AutomationCurve.logarithmic(1.0e-8)
    )
    assert abs(log_near_zero - 3.0) < 1e-9

    log_pos = interpolate_segment(
        0.0, 10.0, 0.5, AutomationCurve.Logarithmic(150.0)
    )
    assert 5.0 < log_pos < 10.0

    bez_val = interpolate_segment(
        0.0,
        1.0,
        0.5,
        AutomationCurve.cubic_bezier(0.42, 0.0, 0.58, 1.0),
    )
    assert abs(bez_val - 0.5) < 1e-9

    # Empty lane and default fallback
    empty = AutomationLane.new(3.5)
    assert empty.default_value() == 3.5
    assert empty.points() == ()
    assert empty.allocated_bytes() == 0
    assert empty.evaluate_at(100, budget) == 3.5
    empty_out = [0.0, 0.0, 0.0]
    empty.evaluate_range(0, empty_out, budget)
    assert empty_out == [3.5, 3.5, 3.5]
    empty.evaluate_range(0, [], budget)

    # Tracked lane with monotonic points
    alloc = AllocTracker()
    lane = AutomationLane.from_points_tracked(
        0.0,
        [
            AutomationPoint.new(10, 1.0, AutomationCurve.Linear),
            AutomationPoint.new(20, 5.0, AutomationCurve.Step),
        ],
        budget,
        alloc,
    )
    assert lane.allocated_bytes() > 0
    assert alloc.allocated_bytes() == lane.allocated_bytes()
    assert lane.evaluate_at(0, budget) == 1.0
    assert lane.evaluate_at(15, budget) == 3.0
    assert lane.evaluate_at(25, budget) == 5.0
    lane.add_point_tracked(AutomationPoint(30, 9.0, AutomationCurve.Linear), alloc)
    assert len(lane.points()) == 3
    lane.release_tracked(alloc)
    assert alloc.allocated_bytes() == 0

    lane.add_point(AutomationPoint(5, 2.0, AutomationCurve.Linear))
    lane.clear()
    assert lane.points() == ()
    assert lane.allocated_bytes() == 0

    # Empty points slice via from_points
    empty2 = AutomationLane.from_points(1.25, [], budget)
    assert empty2.default_value() == 1.25


def test_warrant_ops_and_dataclasses() -> None:
    assert validate_node_budget_u64(100, 5) == NodeCount(105)
    assert validate_edge_budget_u64(1024, 16) == EdgeCount(1040)
    assert validate_topo_step_u64(3, 4, 10) == TopoStep(2, 5)
    assert advance_pdc_latency_u64(512, 256) == LatencySamples(768)
    assert compute_branch_delay_u64(1024, 256, 128) == BranchCompensation(
        384, 640
    )
    assert validate_automation_segment_u64(1000, 2000, 1250, 16) == AutomationSpan(
        1000, 250
    )
    assert validate_work_budget_u64(1000, 250) == BudgetRemaining(750)

    # Error constructors and numeric helpers coverage
    assert flush_ftz_f64(-0.0) == 0.0
    assert canonicalize_f64("x", 0.5, 1.0) == 0.5
    assert checked_alloc_bytes(4, 8) == 32
    assert resolve_work_budget(None).limit() == MAX_WORK_BUDGET

    # Repr & equality checks on Budget & AllocTracker
    b1 = WorkBudget.new(100)
    b2 = WorkBudget.new(100)
    assert b1 == b2
    assert b1 != "not a budget"
    assert "WorkBudget(" in repr(b1)
    assert b1.limit() == 100

    a1 = AllocTracker()
    a2 = AllocTracker()
    assert a1 == a2
    assert a1 != "not a tracker"
    assert "AllocTracker(" in repr(a1)

    # Dataclass validation checks
    nl = PdcNodeLatency(NodeId(0), 0, 10, 0, 10, 0, True)
    ed = PdcEdgeDelay(EdgeId(0), NodeId(0), NodeId(1), PortKind.Audio, 10, 10, 0)
    plan = RoutingPlan((NodeId(0),), 10, (nl,), (ed,))
    assert plan.node_latency(NodeId(0)) == nl
    assert plan.edge_delay(EdgeId(0)) == ed
    assert PortSpec.midi_in("m_in").direction == PortDirection.Input
    assert PortSpec.midi_out("m_out").direction == PortDirection.Output
    assert (
        EdgeSpec(
            EdgeId(0), NodeId(0), PortId(0), NodeId(1), PortId(0), PortKind.Midi
        ).kind
        == PortKind.Midi
    )

    with raises(RoutingError):
        NodeCount(MAX_NODES + 1)
    with raises(RoutingError):
        EdgeCount(MAX_EDGES + 1)
    with raises(RoutingError):
        TopoStep(0, MAX_NODES + 1)
    with raises(RoutingError):
        LatencySamples(MAX_LATENCY_SAMPLES + 1)
    with raises(RoutingError):
        BranchCompensation(MAX_LATENCY_SAMPLES + 1, 0)
    with raises(RoutingError):
        AutomationSpan(0, 0)
    with raises(RoutingError):
        AutomationSpan(10, 11)
    with raises(RoutingError):
        BudgetRemaining(MAX_WORK_BUDGET + 1)
    assert MAX_AUTOMATION_POINTS == 65_536


def register_tests(suite: Suite) -> None:
    """Register all unit tests with the TAP v14 suite."""
    register_module_tests(suite, "unit", globals())


if __name__ == "__main__":
    s = Suite()
    register_tests(s)
    raise SystemExit(run_main(s))
