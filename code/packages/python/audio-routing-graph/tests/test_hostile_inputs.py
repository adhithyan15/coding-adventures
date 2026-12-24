"""Hostile-input & Zero-CVE regression tests for audio-routing-graph (AUD08)."""

from __future__ import annotations

import math

from _harness import raises, register_module_tests
from coding_adventures_test_bootstrap import Suite, run_main

from audio_routing_graph import (
    MAX_ALLOC_BYTES,
    MAX_AUTOMATION_POINTS,
    MAX_AUTOMATION_VALUE,
    MAX_CHANNELS,
    MAX_EDGES,
    MAX_LABEL_BYTES,
    MAX_LATENCY_SAMPLES,
    MAX_NODES,
    MAX_PORTS_PER_NODE,
    MAX_RENDER_BLOCK_FRAMES,
    MAX_SAMPLE_AMPLITUDE,
    MAX_WORK_BUDGET,
    SUBNORMAL_THRESHOLD,
    U64_MAX,
    AllocTracker,
    AutomationCurve,
    AutomationLane,
    AutomationPoint,
    DelayLine,
    DryWetAligner,
    DryWetAlignment,
    EdgeId,
    EdgeSpec,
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
    WorkBudget,
    compute_delay_buffer_frames,
    compute_dry_wet_alignment,
    interpolate_segment,
    resolve_work_budget,
)


def _make_io_node(label: str, latency: int, ch: int) -> NodeSpec:
    return NodeSpec.new(
        label,
        latency,
        [
            PortSpec.audio_in("in", ch),
            PortSpec.audio_out("out", ch),
        ],
    )


def test_hostile_cycles_self_loops_duplicates_and_port_mismatches() -> None:
    budget = WorkBudget.default_max()
    g = RoutingGraph()

    n0 = g.add_node(_make_io_node("n0", 10, 2), budget)
    n1 = g.add_node(_make_io_node("n1", 20, 2), budget)
    n2 = g.add_node(
        NodeSpec.new(
            "midi_sc",
            0,
            [
                PortSpec.midi_in("m_in"),
                PortSpec.midi_out("m_out"),
                PortSpec.sidechain_in("sc_in", 2),
                PortSpec.audio_in("mono_in", 1),
            ],
        ),
        budget,
    )

    # Self-loop rejected atomically.
    with raises(RoutingError) as exc:
        g.add_edge(n0, PortId(1), n0, PortId(0), budget)
    assert exc.value.kind == "CycleDetected"  # type: ignore[union-attr]
    assert g.edge_count() == 0

    # Valid edge n0 -> n1.
    e01 = g.add_edge(n0, PortId(1), n1, PortId(0), budget)
    assert g.edge_count() == 1

    # Duplicate edge rejected.
    with raises(RoutingError) as exc:
        g.add_edge(n0, PortId(1), n1, PortId(0), budget)
    assert exc.value.kind == "DuplicateEdge"  # type: ignore[union-attr]
    assert g.edge_count() == 1

    # 2-hop cycle n1 -> n0 rejected atomically.
    with raises(RoutingError) as exc:
        g.add_edge(n1, PortId(1), n0, PortId(0), budget)
    assert exc.value.kind == "CycleDetected"  # type: ignore[union-attr]
    assert g.edge_count() == 1

    # Direction mismatches (Input -> Input, Output -> Output).
    with raises(RoutingError) as exc:
        g.add_edge(n0, PortId(0), n1, PortId(0), budget)
    assert exc.value.kind == "PortMismatch"  # type: ignore[union-attr]
    with raises(RoutingError) as exc:
        g.add_edge(n0, PortId(1), n1, PortId(1), budget)
    assert exc.value.kind == "PortMismatch"  # type: ignore[union-attr]

    # Kind & channel mismatches.
    with raises(RoutingError) as exc:
        g.add_edge(n0, PortId(1), n2, PortId(0), budget)  # Audio -> Midi
    assert exc.value.kind == "PortMismatch"  # type: ignore[union-attr]
    with raises(RoutingError) as exc:
        g.add_edge(n2, PortId(1), n1, PortId(0), budget)  # Midi -> Audio
    assert exc.value.kind == "PortMismatch"  # type: ignore[union-attr]
    with raises(RoutingError) as exc:
        g.add_edge(n0, PortId(1), n2, PortId(3), budget)  # 2ch -> 1ch
    assert exc.value.kind == "PortMismatch"  # type: ignore[union-attr]

    # Audio -> Sidechain (matching 2ch) succeeds.
    sc_edge = g.add_edge(n0, PortId(1), n2, PortId(2), budget)
    assert g.edge(sc_edge).kind == PortKind.Sidechain  # type: ignore[union-attr]

    # Missing node / port rejected.
    with raises(RoutingError) as exc:
        g.add_edge(NodeId(999), PortId(0), n1, PortId(0), budget)
    assert exc.value.kind == "NotFound"  # type: ignore[union-attr]
    with raises(RoutingError) as exc:
        g.add_edge(n0, PortId(99), n1, PortId(0), budget)
    assert exc.value.kind == "NotFound"  # type: ignore[union-attr]

    # Disconnected node + compiled state check.
    isolated = g.add_node(_make_io_node("iso", 5, 2), budget)
    plan = g.compile(budget)
    assert plan.node_latency(isolated).arrival_latency_samples == 0  # type: ignore[union-attr]
    assert plan.node_latency(isolated).sink_delay_samples == 25  # type: ignore[union-attr]
    assert plan.edge_delay(e01).branch_delay_samples == 0  # type: ignore[union-attr]


def test_hostile_deep_512_node_cycle_check_has_zero_recursion() -> None:
    budget = WorkBudget.default_max()
    g = RoutingGraph()
    ids: list[NodeId] = []
    for i in range(MAX_NODES):
        ids.append(g.add_node(_make_io_node(f"n{i}", 1, 1), budget))
    for i in range(MAX_NODES - 1):
        g.add_edge(ids[i], PortId(1), ids[i + 1], PortId(0), budget)

    # Closing a 512-node cycle must fail closed iteratively without stack overflow.
    with raises(RoutingError) as exc:
        g.add_edge(ids[MAX_NODES - 1], PortId(1), ids[0], PortId(0), budget)
    assert exc.value.kind == "CycleDetected"  # type: ignore[union-attr]

    plan = g.compile(budget)
    assert plan.total_latency_samples == MAX_NODES


def test_hostile_latency_overflow_rejected() -> None:
    budget = WorkBudget.default_max()
    with raises(RoutingError) as exc:
        NodeSpec.new("bad", MAX_LATENCY_SAMPLES + 1, [])
    assert exc.value.kind == "LimitExceeded"  # type: ignore[union-attr]
    assert exc.value.limit == "MAX_LATENCY_SAMPLES"  # type: ignore[union-attr]

    g = RoutingGraph()
    n0 = g.add_node(_make_io_node("n0", 600_000, 1), budget)
    n1 = g.add_node(_make_io_node("n1", 600_000, 1), budget)
    g.add_edge(n0, PortId(1), n1, PortId(0), budget)

    with raises(RoutingError) as exc:
        g.compile(budget)
    assert exc.value.kind == "LimitExceeded"  # type: ignore[union-attr]
    assert g.is_dirty()
    assert g.cached_plan() is None

    with raises(RoutingError) as exc:
        g.set_node_latency(n0, MAX_LATENCY_SAMPLES + 1)
    assert exc.value.kind == "LimitExceeded"  # type: ignore[union-attr]
    assert g.node(n0).latency_samples == 600_000  # type: ignore[union-attr]

    with raises(RoutingError) as exc:
        DelayLine.new(2, MAX_LATENCY_SAMPLES + 1)
    assert exc.value.kind == "LimitExceeded"  # type: ignore[union-attr]

    with raises(RoutingError):
        compute_delay_buffer_frames(MAX_LATENCY_SAMPLES + 1, 1)
    with raises(RoutingError):
        compute_delay_buffer_frames(0, MAX_RENDER_BLOCK_FRAMES + 1)
    with raises(RoutingError):
        compute_dry_wet_alignment(MAX_LATENCY_SAMPLES + 1, 0)
    with raises(RoutingError):
        compute_dry_wet_alignment(0, MAX_LATENCY_SAMPLES + 1)


def test_hostile_automation_nan_inf_denormals_non_monotonic_and_bezier() -> None:
    budget = WorkBudget.default_max()

    for bad in (
        math.nan,
        math.inf,
        -math.inf,
        MAX_AUTOMATION_VALUE + 1.0,
        -MAX_AUTOMATION_VALUE - 1.0,
        True,
        "1.0",
    ):
        with raises(RoutingError) as exc:
            AutomationLane.new(bad)  # type: ignore[arg-type]
        assert exc.value.kind == "InvalidParameter"  # type: ignore[union-attr]
        with raises(RoutingError) as exc2:
            AutomationPoint.new(0, bad, AutomationCurve.Linear)  # type: ignore[arg-type]
        assert exc2.value.kind == "InvalidParameter"  # type: ignore[union-attr]

    for bad_curve_fn in (
        lambda: AutomationCurve.Exponential(math.nan),
        lambda: AutomationCurve.Exponential(math.inf),
        lambda: AutomationCurve.Logarithmic(-0.5),
        lambda: AutomationCurve.Logarithmic(math.nan),
        lambda: AutomationCurve.CubicBezier(-0.01, 0.0, 0.5, 1.0),
        lambda: AutomationCurve.CubicBezier(0.5, 1.01, 0.5, 1.0),
        lambda: AutomationCurve.CubicBezier(0.5, 0.0, math.nan, 1.0),
        lambda: AutomationCurve(kind="Unknown"),
    ):
        with raises(RoutingError) as exc:
            bad_curve_fn()
        assert exc.value.kind == "InvalidParameter"  # type: ignore[union-attr]

    # FTZ canonicalization of -0.0 and subnormal (< 1e-30).
    lane = AutomationLane.new(-0.0)
    assert math.copysign(1.0, lane.default_value()) > 0.0
    lane.add_point(
        AutomationPoint.new(10, 0.5 * SUBNORMAL_THRESHOLD, AutomationCurve.Linear)
    )
    assert lane.points()[0].value == 0.0
    assert math.copysign(1.0, lane.points()[0].value) > 0.0

    # Non-monotonic point rejected atomically.
    with raises(RoutingError) as exc:
        lane.add_point(AutomationPoint.new(9, 1.0, AutomationCurve.Step))
    assert exc.value.kind == "InvalidParameter"  # type: ignore[union-attr]
    assert len(lane.points()) == 1

    # Degenerate CubicBezier slopes terminate cleanly and stay finite/bounded.
    lane.add_point(
        AutomationPoint.new(
            20, 0.0, AutomationCurve.CubicBezier(0.0, 1.0, 1.0, 0.0)
        )
    )
    lane.add_point(AutomationPoint.new(120, 10.0, AutomationCurve.Linear))
    out = [math.nan] * 101
    lane.evaluate_range(20, out, budget)
    for v in out:
        assert math.isfinite(v) and 0.0 <= v <= 10.0

    # Overflow end_sample in evaluate_range rejected atomically without touching out.
    sentinel = [42.0] * 4
    with raises(RoutingError) as exc:
        lane.evaluate_range(U64_MAX - 2, sentinel, budget)
    assert exc.value.kind == "ArithmeticOverflow"  # type: ignore[union-attr]
    assert sentinel == [42.0] * 4

    with raises(RoutingError):
        interpolate_segment(0.0, 1.0, math.nan, AutomationCurve.Linear)
    with raises(RoutingError):
        interpolate_segment(0.0, 1.0, True, AutomationCurve.Linear)  # type: ignore[arg-type]


def test_hostile_work_budget_exhaustion_zeroing_and_non_rollback() -> None:
    for bad_lim in (-1, True, False, "100"):
        with raises(RoutingError) as exc:
            WorkBudget.new(bad_lim)  # type: ignore[arg-type]
        assert exc.value.kind == "InvalidParameter"  # type: ignore[union-attr]

    with raises(RoutingError) as exc:
        WorkBudget.new(MAX_WORK_BUDGET + 1)
    assert exc.value.kind == "LimitExceeded"  # type: ignore[union-attr]

    zero_b = WorkBudget.new(0)
    assert zero_b.remaining() == 0
    with raises(RoutingError) as exc:
        zero_b.charge(1)
    assert exc.value.kind == "WorkBudgetExhausted"  # type: ignore[union-attr]
    assert zero_b.remaining() == 0

    for bad_units in (-1, True, "5"):
        b = WorkBudget.new(10)
        with raises(RoutingError):
            b.charge(bad_units)  # type: ignore[arg-type]
        with raises(RoutingError):
            b.check_available(bad_units)  # type: ignore[arg-type]

    with raises(RoutingError):
        resolve_work_budget("not a budget")  # type: ignore[arg-type]

    # Upfront exhaustion on check_available zeroes remaining!
    tight = WorkBudget.new(5)
    line = DelayLine.new(2, 4)
    in_l = [1.0] * 4
    in_r = [2.0] * 4
    out_l = [99.0] * 4
    out_r = [99.0] * 4
    with raises(RoutingError) as exc:
        line.process_block([in_l, in_r], [out_l, out_r], tight)
    assert exc.value.kind == "WorkBudgetExhausted"  # type: ignore[union-attr]
    assert out_l == [99.0] * 4
    assert tight.remaining() == 0

    # Mid-scan NaN failure in DelayLine.process_block permanently deducts spent work!
    ample = WorkBudget.new(100)
    bad_in_r = [2.0, 2.0, math.nan, 2.0]
    with raises(RoutingError) as exc:
        line.process_block([in_l, bad_in_r], [out_l, out_r], ample)
    assert exc.value.kind == "InvalidParameter"  # type: ignore[union-attr]
    assert ample.spent() == 7
    assert ample.remaining() == 93
    assert out_l == [99.0] * 4
    assert out_r == [99.0] * 4

    too_loud = [MAX_SAMPLE_AMPLITUDE + 1.0] * 4
    with raises(RoutingError):
        line.process_block([too_loud, in_r], [out_l, out_r], ample)

    # DryWetAligner also leaves output untouched on NaN and never rolls back budget.
    aligner = DryWetAligner.new(1, 0, 2)
    out = [77.0] * 4
    spent_before = ample.spent()
    with raises(RoutingError):
        aligner.mix_blocks([in_l], [bad_in_r], 0.5, [out], ample)
    assert ample.spent() > spent_before
    assert out == [77.0] * 4

    for bad_mix in (-0.1, 1.1, math.nan, True):
        with raises(RoutingError):
            aligner.mix_blocks([in_l], [in_r], bad_mix, [out], ample)  # type: ignore[arg-type]


def test_hostile_resource_caps_nodes_edges_ports_points_and_alloc_bytes() -> None:
    budget = WorkBudget.default_max()

    # MAX_PORTS_PER_NODE cap.
    too_many_ports = [
        PortSpec.new(f"p{i}", PortKind.Audio, PortDirection.Input, 1)
        for i in range(MAX_PORTS_PER_NODE + 1)
    ]
    with raises(RoutingError) as exc:
        NodeSpec.new("wide", 0, too_many_ports)
    assert exc.value.kind == "LimitExceeded"  # type: ignore[union-attr]
    assert exc.value.limit == "MAX_PORTS_PER_NODE"  # type: ignore[union-attr]

    # MAX_NODES cap.
    g = RoutingGraph()
    for i in range(MAX_NODES):
        g.add_node(_make_io_node(f"n{i}", 0, 1), budget)
    with raises(RoutingError) as exc:
        g.add_node(_make_io_node("overflow", 0, 1), budget)
    assert exc.value.kind == "LimitExceeded"  # type: ignore[union-attr]
    assert exc.value.limit == "MAX_NODES"  # type: ignore[union-attr]

    # MAX_EDGES cap.
    g_edges = RoutingGraph()
    src_ports = [PortSpec.audio_out(f"o{i}", 1) for i in range(MAX_PORTS_PER_NODE)]
    dst_ports = [PortSpec.audio_in(f"i{i}", 1) for i in range(MAX_PORTS_PER_NODE)]
    a = g_edges.add_node(NodeSpec.new("a", 0, src_ports), budget)
    b = g_edges.add_node(NodeSpec.new("b", 0, dst_ports), budget)
    for sp in range(MAX_PORTS_PER_NODE):
        for dp in range(MAX_PORTS_PER_NODE):
            g_edges.add_edge(a, PortId(sp), b, PortId(dp), budget)
    assert g_edges.edge_count() == MAX_EDGES
    c = g_edges.add_node(_make_io_node("c", 0, 1), budget)
    with raises(RoutingError) as exc:
        g_edges.add_edge(c, PortId(1), b, PortId(0), budget)
    assert exc.value.kind == "LimitExceeded"  # type: ignore[union-attr]
    assert exc.value.limit == "MAX_EDGES"  # type: ignore[union-attr]

    # MAX_AUTOMATION_POINTS cap.
    pts = [
        AutomationPoint.new(i, 0.5, AutomationCurve.Step)
        for i in range(MAX_AUTOMATION_POINTS)
    ]
    lane = AutomationLane.from_points(0.0, pts, budget)
    with raises(RoutingError) as exc:
        lane.add_point(
            AutomationPoint.new(MAX_AUTOMATION_POINTS, 1.0, AutomationCurve.Linear)
        )
    assert exc.value.kind == "LimitExceeded"  # type: ignore[union-attr]
    pts.append(
        AutomationPoint.new(MAX_AUTOMATION_POINTS, 1.0, AutomationCurve.Linear)
    )
    with raises(RoutingError) as exc:
        AutomationLane.from_points(0.0, pts, budget)
    assert exc.value.kind == "LimitExceeded"  # type: ignore[union-attr]

    # MAX_ALLOC_BYTES cumulative cap via DelayLine.new_tracked.
    alloc = AllocTracker()
    d0 = DelayLine.new_tracked(16, MAX_LATENCY_SAMPLES, alloc)
    assert alloc.allocated_bytes() == MAX_ALLOC_BYTES
    with raises(RoutingError) as exc:
        DelayLine.new_tracked(1, 1, alloc)
    assert exc.value.kind == "LimitExceeded"  # type: ignore[union-attr]
    assert exc.value.limit == "MAX_ALLOC_BYTES"  # type: ignore[union-attr]
    d0.release_tracked(alloc)
    assert alloc.allocated_bytes() == 0
    DelayLine.new_tracked(1, 1, alloc)

    # DryWetAligner.new_tracked rolls back dry_line if wet_line exceeds MAX_ALLOC_BYTES.
    alloc2 = AllocTracker()
    half = DelayLine.new_tracked(16, MAX_LATENCY_SAMPLES, alloc2)
    with raises(RoutingError):
        DryWetAligner.new_tracked(1, 0, 1, alloc2)
    assert alloc2.allocated_bytes() == MAX_ALLOC_BYTES
    half.release_tracked(alloc2)

    # MAX_RENDER_BLOCK_FRAMES cap.
    buf = [0.0] * (MAX_RENDER_BLOCK_FRAMES + 1)
    with raises(RoutingError) as exc:
        lane.evaluate_range(0, buf, budget)
    assert exc.value.kind == "LimitExceeded"  # type: ignore[union-attr]
    assert exc.value.limit == "MAX_RENDER_BLOCK_FRAMES"  # type: ignore[union-attr]


def test_hostile_remove_node_atomicity_and_edge_scan_budget_charging() -> None:
    budget = WorkBudget.default_max()
    g = RoutingGraph()

    slow = g.add_node(_make_io_node("slow", 500, 2), budget)
    fast = g.add_node(_make_io_node("fast", 10, 2), budget)
    sink = g.add_node(
        NodeSpec.new(
            "sink",
            0,
            [PortSpec.audio_in("in0", 2), PortSpec.audio_in("in1", 2)],
        ),
        budget,
    )

    g.add_edge(slow, PortId(1), sink, PortId(0), budget)
    e_fast = g.add_edge(fast, PortId(1), sink, PortId(1), budget)

    plan = g.compile(budget)
    assert plan.total_latency_samples == 500
    assert plan.edge_delay(e_fast).branch_delay_samples == 490  # type: ignore[union-attr]
    assert not g.is_dirty()

    # Tight budget on remove_node fails atomically without deleting edges/nodes.
    tight = WorkBudget.new(2)
    with raises(RoutingError) as exc:
        g.remove_node(slow, tight)
    assert exc.value.kind == "WorkBudgetExhausted"  # type: ignore[union-attr]
    assert g.node_count() == 3
    assert g.edge_count() == 2
    assert not g.is_dirty()
    assert tight.remaining() == 0

    g.remove_node(slow, budget)
    assert g.is_dirty()
    assert g.node_count() == 2
    assert g.edge_count() == 1
    plan2 = g.compile(budget)
    assert plan2.total_latency_samples == 10
    assert plan2.edge_delay(e_fast).branch_delay_samples == 0  # type: ignore[union-attr]

    # remove_edge on missing EdgeId charges per scanned edge.
    g2 = RoutingGraph()
    a = g2.add_node(_make_io_node("a", 0, 1), budget)
    ports = [PortSpec.audio_in(f"in{i}", 1) for i in range(32)]
    b = g2.add_node(NodeSpec.new("b", 0, ports), budget)
    for i in range(32):
        g2.add_edge(a, PortId(1), b, PortId(i), budget)
    scan_budget = WorkBudget.new(100)
    with raises(RoutingError) as exc:
        g2.remove_edge(EdgeId(999_999), scan_budget)
    assert exc.value.kind == "NotFound"  # type: ignore[union-attr]
    assert scan_budget.spent() == 32

    compile_budget = WorkBudget.new(200)
    g2.compile(compile_budget)
    assert compile_budget.spent() == 3 * 2 + 2 * 32


def test_hostile_automation_binary_search_and_cubic_bezier_budget_charging() -> None:
    budget = WorkBudget.default_max()
    curve = AutomationCurve.CubicBezier(1.0, 0.0, 0.0, 1.0)
    pts = [
        AutomationPoint.new(i * 100, 0.0, curve)
        for i in range(MAX_AUTOMATION_POINTS - 1)
    ]
    pts.append(
        AutomationPoint.new(
            MAX_AUTOMATION_POINTS * 100, 1.0, AutomationCurve.Linear
        )
    )
    lane = AutomationLane.from_points(0.0, pts, budget)

    eval_budget = WorkBudget.new(200)
    sample = (MAX_AUTOMATION_POINTS - 2) * 100 + 51
    val = lane.evaluate_at(sample, eval_budget)
    assert math.isfinite(val) and 0.0 <= val <= 1.0
    assert eval_budget.spent() >= 22

    tight = WorkBudget.new(64)
    out = [42.0] * 16
    with raises(RoutingError) as exc:
        lane.evaluate_range(sample, out, tight)
    assert exc.value.kind == "WorkBudgetExhausted"  # type: ignore[union-attr]
    assert tight.remaining() == 0
    assert out == [42.0] * 16


def test_hostile_dry_wet_mix_blocks_1ulp_clamp_passes_downstream_delay_line() -> None:
    budget = WorkBudget.default_max()
    aligner = DryWetAligner.new(1, 0, 2)
    downstream = DelayLine.new(1, 2)

    dry = [MAX_SAMPLE_AMPLITUDE] * 8
    wet = [MAX_SAMPLE_AMPLITUDE] * 8
    mixed = [0.0] * 8
    delayed = [0.0] * 8

    aligner.mix_blocks([dry], [wet], 0.059, [mixed], budget)
    for s in mixed:
        assert -MAX_SAMPLE_AMPLITUDE <= s <= MAX_SAMPLE_AMPLITUDE
    downstream.process_block([mixed], [delayed], budget)


def test_hostile_python_type_sequence_and_dataclass_guards() -> None:
    # Reject bools and string/bytes sequences upfront without materialization.
    bad_seqs = ("abcd", b"abcd", bytearray(b"abcd"), memoryview(b"abcd"), 123, True)
    for bad_seq in bad_seqs:
        with raises(RoutingError):
            NodeSpec.new("n", 0, bad_seq)  # type: ignore[arg-type]
        with raises(RoutingError):
            AutomationLane.from_points(0.0, bad_seq)  # type: ignore[arg-type]

    for bad_label in ("", "x" * (MAX_LABEL_BYTES + 1), 123, "\ud800"):
        with raises(RoutingError):
            PortSpec.audio_in(bad_label, 1)  # type: ignore[arg-type]

    for bad_ch in (0, -1, MAX_CHANNELS + 1, True, False, "2"):
        with raises(RoutingError):
            PortSpec.audio_in("in", bad_ch)  # type: ignore[arg-type]

    # Reject wrong types in dataclasses and methods.
    with raises(RoutingError):
        NodeId(True)
    with raises(RoutingError):
        PortId(-1)
    with raises(RoutingError):
        EdgeId(U64_MAX + 1)
    with raises(RoutingError):
        PortSpec("in", "Audio", PortDirection.Input, 1)  # type: ignore[arg-type]
    with raises(RoutingError):
        PortSpec("in", PortKind.Audio, "Input", 1)  # type: ignore[arg-type]
    with raises(RoutingError):
        NodeSpec("n", 0, ("not_a_port",))  # type: ignore[arg-type]
    with raises(RoutingError):
        EdgeSpec("e", NodeId(0), PortId(0), NodeId(1), PortId(0), PortKind.Audio)  # type: ignore[arg-type]
    with raises(RoutingError):
        PdcNodeLatency("n", 0, 0, 0, 0, 0, True)  # type: ignore[arg-type]
    with raises(RoutingError):
        PdcNodeLatency(NodeId(0), MAX_NODES, 0, 0, 0, 0, True)
    with raises(RoutingError):
        PdcNodeLatency(NodeId(0), 0, 0, 0, 0, 0, "yes")  # type: ignore[arg-type]
    with raises(RoutingError):
        PdcEdgeDelay("e", NodeId(0), NodeId(1), PortKind.Audio, 0, 0, 0)  # type: ignore[arg-type]
    with raises(RoutingError):
        RoutingPlan(("bad",), 0, (), ())  # type: ignore[arg-type]
    with raises(RoutingError):
        RoutingPlan((), 0, ("bad",), ())  # type: ignore[arg-type]
    with raises(RoutingError):
        RoutingPlan((), 0, (), ("bad",))  # type: ignore[arg-type]
    with raises(RoutingError):
        AutomationPoint(0, 0.0, "Linear")  # type: ignore[arg-type]

    # Reject bytearray / tuple as mutable output sequences in DelayLine/AutomationLane.
    dl = DelayLine.new(1, 2)
    with raises(RoutingError):
        dl.process_block([[1.0, 2.0]], bytearray(2))  # type: ignore[arg-type]
    with raises(RoutingError):
        dl.process_block([[1.0, 2.0]], ((0.0, 0.0),))  # type: ignore[arg-type]
    with raises(RoutingError):
        dl.process_block([[1.0, 2.0]], [[0.0]])  # length mismatch
    with raises(RoutingError):
        dl.process_block([[1.0], [2.0]], [[0.0], [0.0]])  # channel mismatch

    lane = AutomationLane.new(0.0)
    with raises(RoutingError):
        lane.evaluate_range(0, bytearray(4))  # type: ignore[arg-type]
    with raises(RoutingError):
        lane.evaluate_range(0, (0.0, 0.0))  # type: ignore[arg-type]

    # Additional type/bounds/method error-branch coverage.
    g = RoutingGraph()
    n0 = g.add_node(_make_io_node("n0", 0, 1))
    n1 = g.add_node(_make_io_node("n1", 0, 1))
    e0 = g.add_edge(n0, PortId(1), n1, PortId(0))
    plan = g.compile()
    for bad_nid in ("bad", 0, True):
        with raises(RoutingError):
            g.node(bad_nid)  # type: ignore[arg-type]
        with raises(RoutingError):
            g.set_node_latency(bad_nid, 0)  # type: ignore[arg-type]
        with raises(RoutingError):
            g.remove_node(bad_nid)  # type: ignore[arg-type]
        with raises(RoutingError):
            plan.node_latency(bad_nid)  # type: ignore[arg-type]
    for bad_eid in ("bad", 0, True):
        with raises(RoutingError):
            g.edge(bad_eid)  # type: ignore[arg-type]
        with raises(RoutingError):
            g.remove_edge(bad_eid)  # type: ignore[arg-type]
        with raises(RoutingError):
            plan.edge_delay(bad_eid)  # type: ignore[arg-type]
    with raises(RoutingError):
        g.add_node("not_spec")  # type: ignore[arg-type]
    with raises(RoutingError):
        g.set_node_latency(NodeId(999), 0)
    with raises(RoutingError):
        g.remove_node(NodeId(999))
    with raises(RoutingError):
        g.add_edge("n0", PortId(1), n1, PortId(0))  # type: ignore[arg-type]
    with raises(RoutingError):
        g.add_edge(n0, 1, n1, PortId(0))  # type: ignore[arg-type]
    with raises(RoutingError):
        g.add_edge(n0, PortId(1), "n1", PortId(0))  # type: ignore[arg-type]
    with raises(RoutingError):
        g.add_edge(n0, PortId(1), n1, 0)  # type: ignore[arg-type]
    with raises(RoutingError):
        g.add_edge(n0, PortId(1), NodeId(999), PortId(0))
    with raises(RoutingError):
        g.add_edge(n0, PortId(1), n1, PortId(99))
    assert g.edge(e0) is not None

    with raises(RoutingError):
        EdgeSpec(
            EdgeId(0), "a", PortId(0), n1, PortId(0), PortKind.Audio  # type: ignore[arg-type]
        )
    with raises(RoutingError):
        EdgeSpec(
            EdgeId(0), n0, "p", n1, PortId(0), PortKind.Audio  # type: ignore[arg-type]
        )
    with raises(RoutingError):
        EdgeSpec(
            EdgeId(0), n0, PortId(0), "b", PortId(0), PortKind.Audio  # type: ignore[arg-type]
        )
    with raises(RoutingError):
        EdgeSpec(
            EdgeId(0), n0, PortId(0), n1, "q", PortKind.Audio  # type: ignore[arg-type]
        )
    with raises(RoutingError):
        EdgeSpec(
            EdgeId(0), n0, PortId(0), n1, PortId(0), "Audio"  # type: ignore[arg-type]
        )
    with raises(RoutingError):
        RoutingPlan((n0,), MAX_LATENCY_SAMPLES + 1, (), ())

    # AllocTracker & checked_alloc_bytes & WorkBudget U64 overflow guards.
    tracker = AllocTracker()
    with raises(RoutingError):
        tracker.check_reserve(U64_MAX)
    with raises(RoutingError):
        DelayLine(1, 0, alloc="bad")  # type: ignore[arg-type]
    with raises(RoutingError):
        DelayLine.new_tracked(1, 0, "bad")  # type: ignore[arg-type]
    with raises(RoutingError):
        dl.release_tracked("bad")  # type: ignore[arg-type]
    with raises(RoutingError):
        DryWetAligner(1, 0, 0, alloc="bad")  # type: ignore[arg-type]
    with raises(RoutingError):
        DryWetAligner.new_tracked(1, 0, 0, "bad")  # type: ignore[arg-type]
    al = DryWetAligner.new(1, 0, 0)
    with raises(RoutingError):
        al.mix_blocks([[1.0], [2.0]], [[1.0]], 0.5, [[0.0]])
    with raises(RoutingError):
        al.mix_blocks([[1.0, 2.0]], [[1.0]], 0.5, [[0.0]])
    with raises(RoutingError):
        DryWetAlignment(MAX_LATENCY_SAMPLES + 1, 0, 0)
    with raises(RoutingError):
        AutomationLane.from_points_tracked(
            0.0, [], None, "bad"  # type: ignore[arg-type]
        )
    with raises(RoutingError):
        lane.add_point_tracked(
            AutomationPoint(0, 0.0, AutomationCurve.Linear),
            "bad",  # type: ignore[arg-type]
        )
    with raises(RoutingError):
        lane.release_tracked("bad")  # type: ignore[arg-type]
    with raises(RoutingError):
        AutomationLane.from_points(0.0, ["bad"])  # type: ignore[arg-type]
    with raises(RoutingError):
        AutomationLane.from_points(
            0.0,
            [
                AutomationPoint(10, 0.0, AutomationCurve.Linear),
                AutomationPoint(5, 1.0, AutomationCurve.Linear),
            ],
        )
    with raises(RoutingError):
        lane.add_point("bad")  # type: ignore[arg-type]
    wb = WorkBudget.new(10)
    with raises(RoutingError):
        wb.check_available(U64_MAX + 1)
    wb2 = WorkBudget.new(10)
    with raises(RoutingError):
        wb2.charge(U64_MAX + 1)


def test_hostile_round1_f1_f3_f4_f5_regressions() -> None:
    # F1: huge Python int (10**400) in interpolate_segment raises RoutingError
    with raises(RoutingError):
        interpolate_segment(0.0, 1.0, 10**400, AutomationCurve.Linear)  # type: ignore[arg-type]

    # F3: cached_plan() cleared on every graph mutation & failed recompiles
    g = RoutingGraph()
    n0 = g.add_node(_make_io_node("n0", 10, 2))
    n1 = g.add_node(_make_io_node("n1", 20, 2))
    g.add_edge(n0, PortId(1), n1, PortId(0))
    plan = g.compile()
    assert g.cached_plan() == plan
    g.remove_node(n0)
    assert g.is_dirty()
    assert g.cached_plan() is None

    g2 = RoutingGraph()
    m0 = g2.add_node(_make_io_node("m0", 10, 2))
    m1 = g2.add_node(_make_io_node("m1", 20, 2))
    e1 = g2.add_edge(m0, PortId(1), m1, PortId(0))
    assert g2.compile().total_latency_samples == 30
    g2.set_node_latency(m0, 600_000)
    assert g2.cached_plan() is None
    g2.set_node_latency(m1, 600_000)
    with raises(RoutingError):
        g2.compile()
    assert g2.cached_plan() is None
    g2.set_node_latency(m0, 10)
    g2.set_node_latency(m1, 20)
    assert g2.compile().total_latency_samples == 30
    g2.remove_edge(e1)
    assert g2.cached_plan() is None
    g2.add_node(_make_io_node("m2", 5, 2))
    assert g2.cached_plan() is None

    # F4: negative subnormals (-1e-31) rejected before FTZ flush, while -0.0 passes
    with raises(RoutingError):
        AutomationCurve.logarithmic(-1.0e-31)
    with raises(RoutingError):
        AutomationCurve.cubic_bezier(-1.0e-31, 0.0, 0.5, 0.5)
    with raises(RoutingError):
        DryWetAligner.new(1, 0, 0).mix_blocks([[1.0]], [[1.0]], -1.0e-31, [[0.0]])
    assert AutomationCurve.logarithmic(-0.0).steepness == 0.0
    out_zero = [[0.0]]
    DryWetAligner.new(1, 0, 0).mix_blocks([[0.0]], [[1.0]], -0.0, out_zero)
    assert out_zero == [[0.0]]

    # F5: multi-channel output buffer aliasing rejected
    shared = [0.0, 0.0]
    with raises(RoutingError):
        DelayLine.new(2, 0).process_block(
            [[1.0, 2.0], [3.0, 4.0]], [shared, shared]
        )
    with raises(RoutingError):
        DryWetAligner.new(2, 0, 0).mix_blocks(
            [[1.0, 2.0], [3.0, 4.0]],
            [[0.0, 0.0], [0.0, 0.0]],
            0.5,
            [shared, shared],
        )


def register_tests(suite: Suite) -> None:
    """Register all hostile-input tests with the TAP v14 suite."""
    register_module_tests(suite, "hostile", globals())


if __name__ == "__main__":
    s = Suite()
    register_tests(s)
    raise SystemExit(run_main(s))
