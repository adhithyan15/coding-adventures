//! Hostile-input & Zero-CVE regression tests for `audio-routing-graph` (`AUD08`).

use audio_routing_graph::{
    AllocTracker, AutomationCurve, AutomationLane, AutomationPoint, DelayLine, DryWetAligner,
    NodeSpec, PortDirection, PortId, PortKind, PortSpec, RoutingError, RoutingGraph, WorkBudget,
    MAX_ALLOC_BYTES, MAX_AUTOMATION_POINTS, MAX_AUTOMATION_VALUE, MAX_EDGES, MAX_LATENCY_SAMPLES,
    MAX_NODES, MAX_PORTS_PER_NODE, MAX_RENDER_BLOCK_FRAMES, MAX_SAMPLE_AMPLITUDE, MAX_WORK_BUDGET,
    SUBNORMAL_THRESHOLD,
};

fn make_io_node(label: &str, latency: u64, ch: usize) -> NodeSpec {
    NodeSpec::new(
        label,
        latency,
        vec![
            PortSpec::audio_in("in", ch).unwrap(),
            PortSpec::audio_out("out", ch).unwrap(),
        ],
    )
    .unwrap()
}

#[test]
fn hostile_cycles_self_loops_duplicates_and_port_mismatches() {
    let mut budget = WorkBudget::default_max();
    let mut g = RoutingGraph::new();

    let n0 = g.add_node(make_io_node("n0", 10, 2), &mut budget).unwrap();
    let n1 = g.add_node(make_io_node("n1", 20, 2), &mut budget).unwrap();
    let n2 = g
        .add_node(
            NodeSpec::new(
                "midi_sc",
                0,
                vec![
                    PortSpec::midi_in("m_in").unwrap(),
                    PortSpec::midi_out("m_out").unwrap(),
                    PortSpec::sidechain_in("sc_in", 2).unwrap(),
                    PortSpec::audio_in("mono_in", 1).unwrap(),
                ],
            )
            .unwrap(),
            &mut budget,
        )
        .unwrap();

    // Self-loop rejected atomically.
    let err = g.add_edge(n0, PortId(1), n0, PortId(0), &mut budget);
    assert!(matches!(err, Err(RoutingError::CycleDetected { .. })));
    assert_eq!(g.edge_count(), 0);

    // Valid edge n0 -> n1.
    let e01 = g.add_edge(n0, PortId(1), n1, PortId(0), &mut budget).unwrap();
    assert_eq!(g.edge_count(), 1);

    // Duplicate edge rejected.
    let dup = g.add_edge(n0, PortId(1), n1, PortId(0), &mut budget);
    assert!(matches!(dup, Err(RoutingError::DuplicateEdge { .. })));
    assert_eq!(g.edge_count(), 1);

    // 2-hop cycle n1 -> n0 rejected atomically.
    let cyc = g.add_edge(n1, PortId(1), n0, PortId(0), &mut budget);
    assert!(matches!(cyc, Err(RoutingError::CycleDetected { .. })));
    assert_eq!(g.edge_count(), 1);

    // Direction mismatches (Input -> Input, Output -> Output).
    assert!(matches!(
        g.add_edge(n0, PortId(0), n1, PortId(0), &mut budget),
        Err(RoutingError::PortMismatch { .. })
    ));
    assert!(matches!(
        g.add_edge(n0, PortId(1), n1, PortId(1), &mut budget),
        Err(RoutingError::PortMismatch { .. })
    ));

    // Kind & channel mismatches.
    assert!(matches!(
        g.add_edge(n0, PortId(1), n2, PortId(0), &mut budget), // Audio -> Midi
        Err(RoutingError::PortMismatch { .. })
    ));
    assert!(matches!(
        g.add_edge(n2, PortId(1), n1, PortId(0), &mut budget), // Midi -> Audio
        Err(RoutingError::PortMismatch { .. })
    ));
    assert!(matches!(
        g.add_edge(n0, PortId(1), n2, PortId(3), &mut budget), // 2ch -> 1ch
        Err(RoutingError::PortMismatch { .. })
    ));

    // Audio -> Sidechain (matching 2ch) succeeds.
    let sc_edge = g.add_edge(n0, PortId(1), n2, PortId(2), &mut budget).unwrap();
    assert_eq!(g.edge(sc_edge).unwrap().kind, PortKind::Sidechain);

    // Missing node / port rejected.
    assert!(matches!(
        g.add_edge(audio_routing_graph::NodeId(999), PortId(0), n1, PortId(0), &mut budget),
        Err(RoutingError::NotFound { kind: "node", .. })
    ));
    assert!(matches!(
        g.add_edge(n0, PortId(99), n1, PortId(0), &mut budget),
        Err(RoutingError::NotFound { kind: "port", .. })
    ));

    // Disconnected node + compiled state check.
    let isolated = g.add_node(make_io_node("iso", 5, 2), &mut budget).unwrap();
    let plan = g.compile(&mut budget).unwrap();
    assert_eq!(plan.node_latency(isolated).unwrap().arrival_latency_samples, 0);
    assert_eq!(plan.node_latency(isolated).unwrap().sink_delay_samples, 25);
    assert_eq!(plan.edge_delay(e01).unwrap().branch_delay_samples, 0);
}

#[test]
fn hostile_deep_512_node_cycle_check_has_zero_recursion() {
    let mut budget = WorkBudget::default_max();
    let mut g = RoutingGraph::new();
    let mut ids = Vec::with_capacity(MAX_NODES);
    for i in 0..MAX_NODES {
        let id = g
            .add_node(make_io_node(&format!("n{i}"), 1, 1), &mut budget)
            .unwrap();
        ids.push(id);
    }
    for i in 0..(MAX_NODES - 1) {
        g.add_edge(ids[i], PortId(1), ids[i + 1], PortId(0), &mut budget)
            .unwrap();
    }
    // Closing a 512-node cycle must fail closed iteratively without stack overflow.
    let err = g.add_edge(ids[MAX_NODES - 1], PortId(1), ids[0], PortId(0), &mut budget);
    assert!(matches!(err, Err(RoutingError::CycleDetected { .. })));

    let plan = g.compile(&mut budget).unwrap();
    assert_eq!(plan.total_latency_samples, MAX_NODES as u64);
}

#[test]
fn hostile_latency_overflow_rejected() {
    let mut budget = WorkBudget::default_max();
    assert!(matches!(
        NodeSpec::new("bad", MAX_LATENCY_SAMPLES + 1, vec![]),
        Err(RoutingError::LimitExceeded {
            limit: "MAX_LATENCY_SAMPLES",
            ..
        })
    ));

    let mut g = RoutingGraph::new();
    let n0 = g
        .add_node(make_io_node("n0", 600_000, 1), &mut budget)
        .unwrap();
    let n1 = g
        .add_node(make_io_node("n1", 600_000, 1), &mut budget)
        .unwrap();
    g.add_edge(n0, PortId(1), n1, PortId(0), &mut budget)
        .unwrap();

    // Combined path latency 1_200_000 > MAX_LATENCY_SAMPLES fails closed in compile().
    assert!(matches!(
        g.compile(&mut budget),
        Err(RoutingError::LimitExceeded {
            limit: "MAX_LATENCY_SAMPLES",
            ..
        })
    ));
    assert!(g.is_dirty());
    assert!(g.cached_plan().is_none());

    // set_node_latency over cap fails atomically.
    assert!(matches!(
        g.set_node_latency(n0, MAX_LATENCY_SAMPLES + 1),
        Err(RoutingError::LimitExceeded {
            limit: "MAX_LATENCY_SAMPLES",
            ..
        })
    ));
    assert_eq!(g.node(n0).unwrap().latency_samples, 600_000);

    // DelayLine over MAX_LATENCY_SAMPLES rejected.
    assert!(matches!(
        DelayLine::new(2, MAX_LATENCY_SAMPLES + 1),
        Err(RoutingError::LimitExceeded {
            limit: "MAX_LATENCY_SAMPLES",
            ..
        })
    ));
}

#[test]
fn hostile_automation_nan_inf_denormals_non_monotonic_and_bezier() {
    let mut budget = WorkBudget::default_max();

    // Non-finite default & point values rejected.
    for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, MAX_AUTOMATION_VALUE + 1.0, -MAX_AUTOMATION_VALUE - 1.0] {
        assert!(matches!(
            AutomationLane::new(bad),
            Err(RoutingError::InvalidParameter { .. })
        ));
        assert!(matches!(
            AutomationPoint::new(0, bad, AutomationCurve::Linear),
            Err(RoutingError::InvalidParameter { .. })
        ));
    }

    // Invalid curves rejected.
    for bad_curve in [
        AutomationCurve::Exponential { steepness: f64::NAN },
        AutomationCurve::Exponential { steepness: f64::INFINITY },
        AutomationCurve::Logarithmic { steepness: -0.5 },
        AutomationCurve::Logarithmic { steepness: f64::NAN },
        AutomationCurve::CubicBezier {
            x1: -0.01,
            y1: 0.0,
            x2: 0.5,
            y2: 1.0,
        },
        AutomationCurve::CubicBezier {
            x1: 0.5,
            y1: 1.01,
            x2: 0.5,
            y2: 1.0,
        },
        AutomationCurve::CubicBezier {
            x1: 0.5,
            y1: 0.0,
            x2: f64::NAN,
            y2: 1.0,
        },
    ] {
        assert!(matches!(
            AutomationPoint::new(0, 0.5, bad_curve),
            Err(RoutingError::InvalidParameter { .. })
        ));
    }

    // FTZ canonicalization of -0.0 and subnormal (< 1e-30).
    let mut lane = AutomationLane::new(-0.0).unwrap();
    assert_eq!(lane.default_value().to_bits(), 0);
    lane.add_point(
        AutomationPoint::new(10, 0.5 * SUBNORMAL_THRESHOLD, AutomationCurve::Linear).unwrap(),
    )
    .unwrap();
    assert_eq!(lane.points()[0].value.to_bits(), 0);

    // Non-monotonic point rejected atomically without mutating lane.
    assert!(matches!(
        lane.add_point(AutomationPoint::new(9, 1.0, AutomationCurve::Step).unwrap()),
        Err(RoutingError::InvalidParameter {
            field: "sample_pos",
            ..
        })
    ));
    assert_eq!(lane.points().len(), 1);

    // Degenerate CubicBezier slopes still terminate cleanly and stay finite/bounded.
    lane.add_point(
        AutomationPoint::new(
            20,
            0.0,
            AutomationCurve::CubicBezier {
                x1: 0.0,
                y1: 1.0,
                x2: 1.0,
                y2: 0.0,
            },
        )
        .unwrap(),
    )
    .unwrap();
    lane.add_point(AutomationPoint::new(120, 10.0, AutomationCurve::Linear).unwrap())
        .unwrap();
    let mut out = vec![f64::NAN; 101];
    lane.evaluate_range(20, &mut out, &mut budget).unwrap();
    for v in &out {
        assert!(v.is_finite() && (0.0..=10.0).contains(v));
    }

    // Overflow end_sample in evaluate_range rejected atomically without touching out.
    let mut sentinel = [42.0_f64; 4];
    assert!(matches!(
        lane.evaluate_range(u64::MAX - 2, &mut sentinel, &mut budget),
        Err(RoutingError::ArithmeticOverflow { .. })
    ));
    assert_eq!(sentinel, [42.0_f64; 4]);
}

#[test]
fn hostile_work_budget_exhaustion_and_non_rollback() {
    assert!(matches!(
        WorkBudget::new(0),
        Err(RoutingError::InvalidParameter { field: "limit", .. })
    ));
    assert!(matches!(
        WorkBudget::new(MAX_WORK_BUDGET + 1),
        Err(RoutingError::LimitExceeded {
            limit: "MAX_WORK_BUDGET",
            ..
        })
    ));

    // Upfront exhaustion on DelayLine::process_block preserves state and budget.
    let mut tight = WorkBudget::new(5).unwrap();
    let mut line = DelayLine::new(2, 4).unwrap();
    let in_l = [1.0; 4];
    let in_r = [2.0; 4];
    let mut out_l = [99.0; 4];
    let mut out_r = [99.0; 4];
    // Needs 8 units (2ch * 4 frames), tight has 5 -> upfront check fails immediately.
    assert!(matches!(
        line.process_block(&[&in_l, &in_r], &mut [&mut out_l, &mut out_r], &mut tight),
        Err(RoutingError::WorkBudgetExhausted { .. })
    ));
    assert_eq!(out_l, [99.0; 4]);
    assert_eq!(tight.remaining(), 5);

    // Mid-scan NaN failure in DelayLine::process_block permanently deducts spent work!
    let mut ample = WorkBudget::new(100).unwrap();
    let bad_in_r = [2.0, 2.0, f64::NAN, 2.0];
    assert!(matches!(
        line.process_block(&[&in_l, &bad_in_r], &mut [&mut out_l, &mut out_r], &mut ample),
        Err(RoutingError::InvalidParameter { .. })
    ));
    // 4 samples on ch0 + 3 samples on ch1 were scanned and charged (7 units), NOT rolled back!
    assert_eq!(ample.spent(), 7);
    assert_eq!(ample.remaining(), 93);
    assert_eq!(out_l, [99.0; 4]);
    assert_eq!(out_r, [99.0; 4]);

    let too_loud = [MAX_SAMPLE_AMPLITUDE + 1.0; 4];
    assert!(matches!(
        line.process_block(&[&too_loud, &in_r], &mut [&mut out_l, &mut out_r], &mut ample),
        Err(RoutingError::InvalidParameter { .. })
    ));

    // DryWetAligner also leaves output untouched on NaN and does not roll back spent budget.
    let mut aligner = DryWetAligner::new(1, 0, 2).unwrap();
    let mut out = [77.0; 4];
    let spent_before = ample.spent();
    assert!(matches!(
        aligner.mix_blocks(&[&in_l], &[&bad_in_r], 0.5, &mut [&mut out], &mut ample),
        Err(RoutingError::InvalidParameter { .. })
    ));
    assert!(ample.spent() > spent_before);
    assert_eq!(out, [77.0; 4]);
}

#[test]
fn hostile_resource_caps_nodes_edges_ports_points_and_alloc_bytes() {
    let mut budget = WorkBudget::default_max();

    // MAX_PORTS_PER_NODE cap.
    let too_many_ports: Vec<PortSpec> = (0..=MAX_PORTS_PER_NODE)
        .map(|i| PortSpec::new(format!("p{i}"), PortKind::Audio, PortDirection::Input, 1).unwrap())
        .collect();
    assert!(matches!(
        NodeSpec::new("wide", 0, too_many_ports),
        Err(RoutingError::LimitExceeded {
            limit: "MAX_PORTS_PER_NODE",
            ..
        })
    ));

    // MAX_NODES cap.
    let mut g = RoutingGraph::new();
    for i in 0..MAX_NODES {
        g.add_node(make_io_node(&format!("n{i}"), 0, 1), &mut budget)
            .unwrap();
    }
    assert!(matches!(
        g.add_node(make_io_node("overflow", 0, 1), &mut budget),
        Err(RoutingError::LimitExceeded {
            limit: "MAX_NODES",
            ..
        })
    ));

    // MAX_EDGES cap (multi-port graph).
    let mut g_edges = RoutingGraph::new();
    let mut src_ports = Vec::new();
    let mut dst_ports = Vec::new();
    for i in 0..MAX_PORTS_PER_NODE {
        src_ports.push(PortSpec::audio_out(format!("o{i}"), 1).unwrap());
        dst_ports.push(PortSpec::audio_in(format!("i{i}"), 1).unwrap());
    }
    let a = g_edges
        .add_node(NodeSpec::new("a", 0, src_ports).unwrap(), &mut budget)
        .unwrap();
    let b = g_edges
        .add_node(NodeSpec::new("b", 0, dst_ports).unwrap(), &mut budget)
        .unwrap();
    for sp in 0..MAX_PORTS_PER_NODE {
        for dp in 0..MAX_PORTS_PER_NODE {
            g_edges
                .add_edge(a, PortId(sp as u32), b, PortId(dp as u32), &mut budget)
                .unwrap();
        }
    }
    assert_eq!(g_edges.edge_count(), MAX_EDGES);
    let c = g_edges
        .add_node(make_io_node("c", 0, 1), &mut budget)
        .unwrap();
    assert!(matches!(
        g_edges.add_edge(c, PortId(1), b, PortId(0), &mut budget),
        Err(RoutingError::LimitExceeded {
            limit: "MAX_EDGES",
            ..
        })
    ));

    // MAX_AUTOMATION_POINTS cap.
    let mut pts = Vec::with_capacity(MAX_AUTOMATION_POINTS + 1);
    for i in 0..MAX_AUTOMATION_POINTS {
        pts.push(AutomationPoint::new(i as u64, 0.5, AutomationCurve::Step).unwrap());
    }
    let mut lane = AutomationLane::from_points(0.0, &pts, &mut budget).unwrap();
    assert!(matches!(
        lane.add_point(AutomationPoint::new(MAX_AUTOMATION_POINTS as u64, 1.0, AutomationCurve::Linear).unwrap()),
        Err(RoutingError::LimitExceeded {
            limit: "MAX_AUTOMATION_POINTS",
            ..
        })
    ));
    pts.push(AutomationPoint::new(MAX_AUTOMATION_POINTS as u64, 1.0, AutomationCurve::Linear).unwrap());
    assert!(matches!(
        AutomationLane::from_points(0.0, &pts, &mut budget),
        Err(RoutingError::LimitExceeded {
            limit: "MAX_AUTOMATION_POINTS",
            ..
        })
    ));

    // MAX_ALLOC_BYTES cumulative cap via DelayLine::new_tracked.
    // 16 ch * 1_048_576 * 8 bytes = 134_217_728 bytes == MAX_ALLOC_BYTES.
    let mut alloc = AllocTracker::new();
    let mut d0 = DelayLine::new_tracked(16, MAX_LATENCY_SAMPLES, &mut alloc).unwrap();
    assert_eq!(alloc.allocated_bytes(), MAX_ALLOC_BYTES);
    assert!(matches!(
        DelayLine::new_tracked(1, 1, &mut alloc),
        Err(RoutingError::LimitExceeded {
            limit: "MAX_ALLOC_BYTES",
            ..
        })
    ));
    d0.release_tracked(&mut alloc);
    assert_eq!(alloc.allocated_bytes(), 0);
    assert!(DelayLine::new_tracked(1, 1, &mut alloc).is_ok());

    // MAX_RENDER_BLOCK_FRAMES cap on DelayLine and AutomationLane.
    let mut buf = vec![0.0_f64; MAX_RENDER_BLOCK_FRAMES + 1];
    assert!(matches!(
        lane.evaluate_range(0, &mut buf, &mut budget),
        Err(RoutingError::LimitExceeded {
            limit: "MAX_RENDER_BLOCK_FRAMES",
            ..
        })
    ));
}

#[test]
fn hostile_remove_node_atomicity_and_edge_scan_budget_charging() {
    let mut budget = WorkBudget::default_max();
    let mut g = RoutingGraph::new();

    let slow = g.add_node(make_io_node("slow", 500, 2), &mut budget).unwrap();
    let fast = g.add_node(make_io_node("fast", 10, 2), &mut budget).unwrap();
    let sink = g
        .add_node(
            NodeSpec::new(
                "sink",
                0,
                vec![
                    PortSpec::audio_in("in0", 2).unwrap(),
                    PortSpec::audio_in("in1", 2).unwrap(),
                ],
            )
            .unwrap(),
            &mut budget,
        )
        .unwrap();

    let _e_slow = g.add_edge(slow, PortId(1), sink, PortId(0), &mut budget).unwrap();
    let e_fast = g.add_edge(fast, PortId(1), sink, PortId(1), &mut budget).unwrap();

    let plan = g.compile(&mut budget).unwrap();
    assert_eq!(plan.total_latency_samples, 500);
    assert_eq!(plan.edge_delay(e_fast).unwrap().branch_delay_samples, 490);
    assert!(!g.is_dirty());

    // Tight budget on remove_node must fail atomically WITHOUT deleting e_slow or leaving
    // cached_plan inconsistent, while permanently deducting initial search cost.
    let mut tight = WorkBudget::new(2).unwrap();
    assert!(matches!(
        g.remove_node(slow, &mut tight),
        Err(RoutingError::WorkBudgetExhausted { .. })
    ));
    assert_eq!(g.node_count(), 3);
    assert_eq!(g.edge_count(), 2);
    assert!(!g.is_dirty());
    assert_eq!(tight.spent(), 1);

    // Succeeding remove_node marks graph dirty and updates PDC cleanly.
    g.remove_node(slow, &mut budget).unwrap();
    assert!(g.is_dirty());
    assert_eq!(g.node_count(), 2);
    assert_eq!(g.edge_count(), 1);
    let plan2 = g.compile(&mut budget).unwrap();
    assert_eq!(plan2.total_latency_samples, 10);
    assert_eq!(plan2.edge_delay(e_fast).unwrap().branch_delay_samples, 0);

    // remove_edge on missing EdgeId must charge per scanned edge, not 1 unit.
    let mut g2 = RoutingGraph::new();
    let a = g2.add_node(make_io_node("a", 0, 1), &mut budget).unwrap();
    let mut ports = Vec::new();
    for i in 0..32 {
        ports.push(PortSpec::audio_in(format!("in{i}"), 1).unwrap());
    }
    let b = g2
        .add_node(NodeSpec::new("b", 0, ports).unwrap(), &mut budget)
        .unwrap();
    for i in 0..32 {
        g2.add_edge(a, PortId(1), b, PortId(i as u32), &mut budget)
            .unwrap();
    }
    let mut scan_budget = WorkBudget::new(100).unwrap();
    assert!(matches!(
        g2.remove_edge(audio_routing_graph::EdgeId(999_999), &mut scan_budget),
        Err(RoutingError::NotFound { kind: "edge", .. })
    ));
    assert_eq!(scan_budget.spent(), 32);

    // compile() when dirty charges 3*n + 2*m units.
    let mut compile_budget = WorkBudget::new(200).unwrap();
    let _ = g2.compile(&mut compile_budget).unwrap();
    assert_eq!(compile_budget.spent(), 3 * 2 + 2 * 32);
}

#[test]
fn hostile_automation_binary_search_and_cubic_bezier_budget_charging() {
    let mut budget = WorkBudget::default_max();
    let mut pts = Vec::with_capacity(MAX_AUTOMATION_POINTS);
    let curve = AutomationCurve::CubicBezier {
        x1: 1.0,
        y1: 0.0,
        x2: 0.0,
        y2: 1.0,
    };
    for i in 0..(MAX_AUTOMATION_POINTS - 1) {
        pts.push(AutomationPoint::new((i as u64) * 100, 0.0, curve).unwrap());
    }
    pts.push(AutomationPoint::new((MAX_AUTOMATION_POINTS as u64) * 100, 1.0, AutomationCurve::Linear).unwrap());

    let lane = AutomationLane::from_points(0.0, &pts, &mut budget).unwrap();

    // Triple-root inflection near u = 0.51 requires Newton/bisection iterations + 17 bsearch steps.
    let mut eval_budget = WorkBudget::new(200).unwrap();
    let sample = ((MAX_AUTOMATION_POINTS as u64) - 2) * 100 + 51;
    let val = lane.evaluate_at(sample, &mut eval_budget).unwrap();
    assert!(val.is_finite() && (0.0..=1.0).contains(&val));
    assert!(
        eval_budget.spent() >= 22,
        "expected binary search (17) + eval (1) + Bezier iterations (>=4) charged, got {}",
        eval_budget.spent()
    );

    // evaluate_range with insufficient budget fails upfront and leaves out untouched.
    let mut tight = WorkBudget::new(64).unwrap();
    let mut out = [42.0_f64; 16];
    assert!(matches!(
        lane.evaluate_range(sample, &mut out, &mut tight),
        Err(RoutingError::WorkBudgetExhausted { .. })
    ));
    assert_eq!(out, [42.0_f64; 16]);
}

#[test]
fn hostile_dry_wet_mix_blocks_1ulp_clamp_passes_downstream_delay_line() {
    let mut budget = WorkBudget::default_max();
    let mut aligner = DryWetAligner::new(1, 0, 2).unwrap();
    let mut downstream = DelayLine::new(1, 2).unwrap();

    let dry = [MAX_SAMPLE_AMPLITUDE; 8];
    let wet = [MAX_SAMPLE_AMPLITUDE; 8];
    let mut mixed = [0.0_f64; 8];
    let mut delayed = [0.0_f64; 8];

    // IEEE-754 (1.0 - 0.059) * 1e6 + 0.059 * 1e6 rounds 1 ULP above 1e6 unless clamped.
    aligner
        .mix_blocks(&[&dry], &[&wet], 0.059, &mut [&mut mixed], &mut budget)
        .unwrap();
    for &s in &mixed {
        assert!((-MAX_SAMPLE_AMPLITUDE..=MAX_SAMPLE_AMPLITUDE).contains(&s));
    }
    downstream
        .process_block(&[&mixed], &mut [&mut delayed], &mut budget)
        .unwrap();
}
