"""Deterministic SplitMix64 property-based tests for audio-routing-graph (AUD08)."""

from __future__ import annotations

import math

from _harness import raises, register_module_tests
from coding_adventures_test_bootstrap import Suite, run_main
from coding_adventures_test_bootstrap.prng import SplitMix64

from audio_routing_graph import (
    MAX_AUTOMATION_POINTS,
    MAX_EDGES,
    MAX_LATENCY_SAMPLES,
    MAX_NODES,
    MAX_WORK_BUDGET,
    U64_MAX,
    AutomationCurve,
    AutomationLane,
    AutomationPoint,
    DelayLine,
    DryWetAligner,
    NodeId,
    NodeSpec,
    PortId,
    PortSpec,
    RoutingError,
    RoutingGraph,
    WorkBudget,
    advance_pdc_latency_u64,
    compute_branch_delay_u64,
    validate_automation_segment_u64,
    validate_edge_budget_u64,
    validate_node_budget_u64,
    validate_topo_step_u64,
    validate_work_budget_u64,
)


def _partition_point_le(points: list[AutomationPoint], sample_pos: int) -> int:
    lo = 0
    hi = len(points)
    while lo < hi:
        mid = (lo + hi) // 2
        if points[mid].sample_pos <= sample_pos:
            lo = mid + 1
        else:
            hi = mid
    return lo


def test_pbt_dag_kahn_tie_breaking_and_pdc_longest_path_oracle() -> None:
    rng = SplitMix64(0x4155_4430_385F_5042)

    for trial in range(48):
        n = rng.bounded(28) + 2
        budget = WorkBudget.default_max()
        g = RoutingGraph()
        own_lat: list[int] = []
        ids: list[NodeId] = []

        for i in range(n):
            lat = rng.bounded(4096)
            own_lat.append(lat)
            ports = [PortSpec.audio_in(f"i{p}", 2) for p in range(n)]
            ports.extend(PortSpec.audio_out(f"o{p}", 2) for p in range(n))
            nid = g.add_node(NodeSpec.new(f"n{i}", lat, ports), budget)
            ids.append(nid)

        adj: list[list[int]] = [[] for _ in range(n)]
        indeg: list[int] = [0] * n
        raw_edges: list[tuple[int, int]] = []
        for u in range(n):
            for v in range(u + 1, n):
                if rng.bounded(4) == 0:
                    g.add_edge(
                        ids[u], PortId(n + v), ids[v], PortId(u), budget
                    )
                    adj[u].append(v)
                    indeg[v] += 1
                    raw_edges.append((u, v))

        plan = g.compile(budget)

        # Independent reference Kahn topological sort with sorted-set tie-breaking.
        ready: list[tuple[int, int]] = [
            (ids[idx].value, idx) for idx, deg in enumerate(indeg) if deg == 0
        ]
        ready.sort()
        ref_topo: list[NodeId] = []
        ref_rank = [0] * n
        ref_arrival = [0] * n
        while ready:
            _, u = ready.pop(0)
            ref_rank[u] = len(ref_topo)
            ref_topo.append(ids[u])
            out_lat = ref_arrival[u] + own_lat[u]
            for v in adj[u]:
                if out_lat > ref_arrival[v]:
                    ref_arrival[v] = out_lat
                indeg[v] -= 1
                if indeg[v] == 0:
                    ready.append((ids[v].value, v))
                    ready.sort()

        assert list(plan.topo_order) == ref_topo, f"trial {trial} topo mismatch"

        ref_total = 0
        for u in range(n):
            nl = plan.node_latency(ids[u])
            assert nl is not None
            assert nl.topo_rank == ref_rank[u]
            assert nl.arrival_latency_samples == ref_arrival[u]
            assert nl.output_latency_samples == ref_arrival[u] + own_lat[u]
            ref_total = max(ref_total, nl.output_latency_samples)
        assert plan.total_latency_samples == ref_total

        for ed in plan.edge_delays:
            su = ids.index(ed.src_node)
            du = ids.index(ed.dst_node)
            assert ref_rank[su] < ref_rank[du]
            expected_edge_arr = ref_arrival[su] + own_lat[su]
            assert ed.edge_arrival_samples == expected_edge_arr
            assert ed.target_arrival_samples == ref_arrival[du]
            assert ed.branch_delay_samples == ref_arrival[du] - expected_edge_arr
            assert (
                ed.edge_arrival_samples + ed.branch_delay_samples
                == ed.target_arrival_samples
            )

        # Incremental mutation equivalence after edge removal.
        edges = g.edges()
        if edges:
            g.remove_edge(edges[0].id, budget)
            plan_after = g.compile(budget)

            fresh = RoutingGraph()
            for i, lat in enumerate(own_lat):
                ports = [PortSpec.audio_in(f"i{p}", 2) for p in range(n)]
                ports.extend(PortSpec.audio_out(f"o{p}", 2) for p in range(n))
                fresh.add_node(NodeSpec.new(f"n{i}", lat, ports), budget)
            for u, v in raw_edges[1:]:
                fresh.add_edge(
                    NodeId(u), PortId(n + v), NodeId(v), PortId(u), budget
                )
            fresh_plan = fresh.compile(budget)
            assert plan_after.topo_order == fresh_plan.topo_order
            assert (
                plan_after.total_latency_samples
                == fresh_plan.total_latency_samples
            )
            assert plan_after.node_latencies == fresh_plan.node_latencies


def test_pbt_delay_line_and_dry_wet_impulse_alignment() -> None:
    rng = SplitMix64(0x4155_4430_385F_5044)

    for _ in range(32):
        budget = WorkBudget.default_max()
        ch = rng.bounded(4) + 1
        dry_lat = rng.bounded(64)
        wet_lat = rng.bounded(64)
        total_frames = 160

        dry_sim = DelayLine.new(ch, dry_lat)
        wet_sim = DelayLine.new(ch, wet_lat)

        impulse = [1.0 if f == 0 else 0.0 for f in range(total_frames)]
        dry_in = [list(impulse) for _ in range(ch)]
        wet_in = [list(impulse) for _ in range(ch)]
        dry_delayed = [[0.0] * total_frames for _ in range(ch)]
        wet_delayed = [[0.0] * total_frames for _ in range(ch)]
        dry_sim.process_block(dry_in, dry_delayed, budget)
        wet_sim.process_block(wet_in, wet_delayed, budget)

        aligner = DryWetAligner.new(ch, dry_lat, wet_lat)
        aligned_pos = aligner.alignment().aligned_latency_samples
        out = [[0.0] * total_frames for _ in range(ch)]
        aligner.mix_blocks(dry_delayed, wet_delayed, 0.5, out, budget)

        for ch_out in out:
            for f, sample in enumerate(ch_out):
                expected = 1.0 if f == aligned_pos else 0.0
                assert abs(sample - expected) < 1e-12


def test_pbt_automation_interpolation_bounds_and_range_parity() -> None:
    rng = SplitMix64(0x4155_4430_385F_4155)

    for trial in range(48):
        budget = WorkBudget.default_max()
        n_pts = rng.bounded(12) + 2
        pts: list[AutomationPoint] = []
        pos = rng.bounded(20)
        for _ in range(n_pts):
            val = (rng.next_float() * 2.0 - 1.0) * 100.0
            kind_pick = rng.bounded(5)
            if kind_pick == 0:
                curve = AutomationCurve.Step
            elif kind_pick == 1:
                curve = AutomationCurve.Linear
            elif kind_pick == 2:
                curve = AutomationCurve.Exponential(
                    (rng.next_float() * 2.0 - 1.0) * 12.0
                )
            elif kind_pick == 3:
                curve = AutomationCurve.Logarithmic(rng.next_float() * 50.0)
            else:
                curve = AutomationCurve.CubicBezier(
                    rng.next_float(),
                    rng.next_float(),
                    rng.next_float(),
                    rng.next_float(),
                )
            pts.append(AutomationPoint.new(pos, val, curve))
            pos += rng.bounded(40) + 1

        lane = AutomationLane.from_points(0.0, pts, budget)
        total = pos + 20
        range_out = [0.0] * total
        lane.evaluate_range(0, range_out, budget)

        for s, rv in enumerate(range_out):
            single = lane.evaluate_at(s, budget)
            assert rv == single, f"trial {trial} sample {s}: {rv} != {single}"
            assert math.isfinite(rv)
            assert not (rv == 0.0 and math.copysign(1.0, rv) < 0.0)

            seg = _partition_point_le(pts, s)
            if seg == 0:
                assert rv == pts[0].value
            elif seg >= len(pts):
                assert rv == pts[-1].value
            else:
                lo = min(pts[seg - 1].value, pts[seg].value)
                hi = max(pts[seg - 1].value, pts[seg].value)
                assert lo - 1e-12 <= rv <= hi + 1e-12


def test_pbt_warrant_exact_domain_oracle_parity() -> None:
    rng = SplitMix64(0x4155_4430_385F_574F)

    for _ in range(4_096):
        pick_a = rng.bounded(6)
        if pick_a == 0:
            a = 0
        elif pick_a == 1:
            a = U64_MAX
        elif pick_a == 2:
            a = U64_MAX - 1
        elif pick_a == 3:
            a = rng.bounded(1024)
        elif pick_a == 4:
            a = rng.bounded(MAX_LATENCY_SAMPLES + 100)
        else:
            a = rng.next_u64()

        pick_b = rng.bounded(5)
        if pick_b == 0:
            b = 0
        elif pick_b == 1:
            b = 1
        elif pick_b == 2:
            b = rng.bounded(1024)
        elif pick_b == 3:
            b = rng.bounded(MAX_LATENCY_SAMPLES + 100)
        else:
            b = rng.next_u64()

        c = rng.bounded(MAX_LATENCY_SAMPLES + 100)

        # 1. validate_node_budget_u64
        node_sum = a + b
        if node_sum > U64_MAX:
            with raises(RoutingError) as exc:
                validate_node_budget_u64(a, b)
            assert exc.value.kind == "ArithmeticOverflow"  # type: ignore[union-attr]
        elif node_sum > MAX_NODES:
            with raises(RoutingError) as exc:
                validate_node_budget_u64(a, b)
            assert exc.value.kind == "LimitExceeded"  # type: ignore[union-attr]
        else:
            assert validate_node_budget_u64(a, b).nodes == node_sum

        # 2. validate_edge_budget_u64
        if node_sum > U64_MAX:
            with raises(RoutingError) as exc:
                validate_edge_budget_u64(a, b)
            assert exc.value.kind == "ArithmeticOverflow"  # type: ignore[union-attr]
        elif node_sum > MAX_EDGES:
            with raises(RoutingError) as exc:
                validate_edge_budget_u64(a, b)
            assert exc.value.kind == "LimitExceeded"  # type: ignore[union-attr]
        else:
            assert validate_edge_budget_u64(a, b).edges == node_sum

        # 3. validate_topo_step_u64
        nc = c % (MAX_NODES + 8)
        if nc == 0:
            with raises(RoutingError) as exc:
                validate_topo_step_u64(a, b, nc)
            assert exc.value.kind == "InvalidParameter"  # type: ignore[union-attr]
        elif nc > MAX_NODES:
            with raises(RoutingError) as exc:
                validate_topo_step_u64(a, b, nc)
            assert exc.value.kind == "LimitExceeded"  # type: ignore[union-attr]
        elif a == 0:
            with raises(RoutingError) as exc:
                validate_topo_step_u64(a, b, nc)
            assert exc.value.kind == "InvalidParameter"  # type: ignore[union-attr]
        elif b >= nc:
            with raises(RoutingError) as exc:
                validate_topo_step_u64(a, b, nc)
            assert exc.value.kind == "OutOfBounds"  # type: ignore[union-attr]
        else:
            step = validate_topo_step_u64(a, b, nc)
            assert step.next_indegree == a - 1
            assert step.next_rank == b + 1

        # 4. advance_pdc_latency_u64
        lat_sum = a + b
        if (
            a > MAX_LATENCY_SAMPLES
            or b > MAX_LATENCY_SAMPLES
            or lat_sum > MAX_LATENCY_SAMPLES
        ):
            with raises(RoutingError) as exc:
                advance_pdc_latency_u64(a, b)
            assert exc.value.kind == "LimitExceeded"  # type: ignore[union-attr]
        else:
            assert advance_pdc_latency_u64(a, b).samples == lat_sum

        # 5. compute_branch_delay_u64
        if (
            c > MAX_LATENCY_SAMPLES
            or a > MAX_LATENCY_SAMPLES
            or b > MAX_LATENCY_SAMPLES
            or lat_sum > MAX_LATENCY_SAMPLES
        ):
            with raises(RoutingError) as exc:
                compute_branch_delay_u64(c, a, b)
            assert exc.value.kind == "LimitExceeded"  # type: ignore[union-attr]
        elif lat_sum > c:
            with raises(RoutingError) as exc:
                compute_branch_delay_u64(c, a, b)
            assert exc.value.kind == "OutOfBounds"  # type: ignore[union-attr]
        else:
            comp = compute_branch_delay_u64(c, a, b)
            assert comp.edge_arrival == lat_sum
            assert comp.branch_delay == c - lat_sum

        # 6. validate_automation_segment_u64
        pts = c % (MAX_AUTOMATION_POINTS + 8)
        ev = rng.next_u64()
        if pts == 0:
            with raises(RoutingError) as exc:
                validate_automation_segment_u64(a, b, ev, pts)
            assert exc.value.kind == "InvalidParameter"  # type: ignore[union-attr]
        elif pts > MAX_AUTOMATION_POINTS:
            with raises(RoutingError) as exc:
                validate_automation_segment_u64(a, b, ev, pts)
            assert exc.value.kind == "LimitExceeded"  # type: ignore[union-attr]
        elif a > b:
            with raises(RoutingError) as exc:
                validate_automation_segment_u64(a, b, ev, pts)
            assert exc.value.kind == "InvalidParameter"  # type: ignore[union-attr]
        elif a == b:
            with raises(RoutingError) as exc:
                validate_automation_segment_u64(a, b, ev, pts)
            assert exc.value.kind == "ZeroDivision"  # type: ignore[union-attr]
        elif ev < a or ev > b:
            with raises(RoutingError) as exc:
                validate_automation_segment_u64(a, b, ev, pts)
            assert exc.value.kind == "OutOfBounds"  # type: ignore[union-attr]
        else:
            span = validate_automation_segment_u64(a, b, ev, pts)
            assert span.segment_len == b - a
            assert span.offset == ev - a

        # 7. validate_work_budget_u64
        if a > MAX_WORK_BUDGET:
            with raises(RoutingError) as exc:
                validate_work_budget_u64(a, b)
            assert exc.value.kind == "LimitExceeded"  # type: ignore[union-attr]
        elif b > a:
            with raises(RoutingError) as exc:
                validate_work_budget_u64(a, b)
            assert exc.value.kind == "WorkBudgetExhausted"  # type: ignore[union-attr]
        else:
            assert validate_work_budget_u64(a, b).remaining == a - b


def register_tests(suite: Suite) -> None:
    """Register all PBT tests with the TAP v14 suite."""
    register_module_tests(suite, "pbt", globals())


if __name__ == "__main__":
    s = Suite()
    register_tests(s)
    raise SystemExit(run_main(s))
