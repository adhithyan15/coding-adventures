//! Deterministic SplitMix64 property-based tests & timed throughput suite
//! for `audio-routing-graph` (`AUD08`).

use audio_routing_graph::{
    advance_pdc_latency_u64, compute_branch_delay_u64, validate_automation_segment_u64,
    validate_edge_budget_u64, validate_node_budget_u64, validate_topo_step_u64,
    validate_work_budget_u64, AutomationCurve, AutomationLane, AutomationPoint, DelayLine,
    DryWetAligner, NodeId, NodeSpec, PortId, PortSpec, RoutingError, RoutingGraph, WorkBudget,
    MAX_AUTOMATION_POINTS, MAX_EDGES, MAX_LATENCY_SAMPLES, MAX_NODES, MAX_WORK_BUDGET,
};
use coding_adventures_test_bootstrap::prng::SplitMix64;
use std::collections::BTreeSet;
use std::time::Instant;

fn rand_bounded(rng: &mut SplitMix64, upper: u64) -> u64 {
    let threshold = upper.wrapping_neg() % upper;
    loop {
        let x = rng.next_u64();
        if x >= threshold {
            return x % upper;
        }
    }
}

fn rand_unit_f64(rng: &mut SplitMix64) -> f64 {
    ((rng.next_u64() >> 11) as f64) / ((1_u64 << 53) as f64)
}

#[test]
fn pbt_dag_kahn_tie_breaking_and_pdc_longest_path_oracle() {
    let mut rng = SplitMix64::new(0x4155_4430_385f_5042);

    for trial in 0..64 {
        let n = (rand_bounded(&mut rng, 28) + 2) as usize;
        let mut budget = WorkBudget::default_max();
        let mut g = RoutingGraph::new();
        let mut own_lat = Vec::with_capacity(n);
        let mut ids = Vec::with_capacity(n);

        for i in 0..n {
            let lat = rand_bounded(&mut rng, 4096);
            own_lat.push(lat);
            let mut ports = Vec::with_capacity(n * 2);
            for p in 0..n {
                ports.push(PortSpec::audio_in(format!("i{p}"), 2).unwrap());
            }
            for p in 0..n {
                ports.push(PortSpec::audio_out(format!("o{p}"), 2).unwrap());
            }
            let id = g
                .add_node(NodeSpec::new(format!("n{i}"), lat, ports).unwrap(), &mut budget)
                .unwrap();
            ids.push(id);
        }

        // Build random forward-only DAG edges with multiple parallel connections.
        let mut adj: Vec<Vec<usize>> = vec![Vec::new(); n];
        let mut indeg = vec![0_usize; n];
        let mut raw_edges: Vec<(usize, usize)> = Vec::new();
        for u in 0..n {
            for v in (u + 1)..n {
                if rand_bounded(&mut rng, 4) == 0 {
                    // Connect u -> v using unique port indices (u's out port v, v's in port u).
                    let _ = g
                        .add_edge(
                            ids[u],
                            PortId((n + v) as u32),
                            ids[v],
                            PortId(u as u32),
                            &mut budget,
                        )
                        .unwrap();
                    adj[u].push(v);
                    indeg[v] += 1;
                    raw_edges.push((u, v));
                }
            }
        }

        let plan = g.compile(&mut budget).unwrap();

        // Independent reference Kahn topological sort with BTreeSet<NodeId> tie-breaking
        // and Bellman/topo longest-path PDC solver.
        let mut ready: BTreeSet<(NodeId, usize)> = BTreeSet::new();
        for (idx, &deg) in indeg.iter().enumerate() {
            if deg == 0 {
                ready.insert((ids[idx], idx));
            }
        }
        let mut ref_topo = Vec::with_capacity(n);
        let mut ref_rank = vec![0_usize; n];
        let mut ref_arrival = vec![0_u64; n];
        while let Some((nid, u)) = ready.pop_first() {
            ref_rank[u] = ref_topo.len();
            ref_topo.push(nid);
            let out_lat = ref_arrival[u] + own_lat[u];
            for &v in &adj[u] {
                if out_lat > ref_arrival[v] {
                    ref_arrival[v] = out_lat;
                }
                indeg[v] -= 1;
                if indeg[v] == 0 {
                    ready.insert((ids[v], v));
                }
            }
        }

        assert_eq!(plan.topo_order, ref_topo, "trial {trial} topo mismatch");

        let mut ref_total = 0_u64;
        for u in 0..n {
            let nl = plan.node_latency(ids[u]).unwrap();
            assert_eq!(nl.topo_rank, ref_rank[u]);
            assert_eq!(nl.arrival_latency_samples, ref_arrival[u]);
            assert_eq!(nl.output_latency_samples, ref_arrival[u] + own_lat[u]);
            ref_total = ref_total.max(nl.output_latency_samples);
        }
        assert_eq!(plan.total_latency_samples, ref_total);

        for ed in &plan.edge_delays {
            let su = ids.iter().position(|&id| id == ed.src_node).unwrap();
            let du = ids.iter().position(|&id| id == ed.dst_node).unwrap();
            assert!(ref_rank[su] < ref_rank[du], "edge violates topological order");
            let expected_edge_arr = ref_arrival[su] + own_lat[su];
            assert_eq!(ed.edge_arrival_samples, expected_edge_arr);
            assert_eq!(ed.target_arrival_samples, ref_arrival[du]);
            assert_eq!(ed.branch_delay_samples, ref_arrival[du] - expected_edge_arr);
            assert_eq!(
                ed.edge_arrival_samples + ed.branch_delay_samples,
                ed.target_arrival_samples
            );
        }

        // Incremental mutation equivalence: remove one edge (if any) and compare with fresh graph.
        if let Some(&first_edge) = g.edges().first() {
            let eid = first_edge.id;
            g.remove_edge(eid, &mut budget).unwrap();
            let plan_after = g.compile(&mut budget).unwrap().clone();

            let mut fresh = RoutingGraph::new();
            for (i, &lat) in own_lat.iter().enumerate().take(n) {
                let mut ports = Vec::with_capacity(n * 2);
                for p in 0..n {
                    ports.push(PortSpec::audio_in(format!("i{p}"), 2).unwrap());
                }
                for p in 0..n {
                    ports.push(PortSpec::audio_out(format!("o{p}"), 2).unwrap());
                }
                fresh
                    .add_node(NodeSpec::new(format!("n{i}"), lat, ports).unwrap(), &mut budget)
                    .unwrap();
            }
            for &(u, v) in raw_edges.iter().skip(1) {
                fresh
                    .add_edge(
                        NodeId(u as u32),
                        PortId((n + v) as u32),
                        NodeId(v as u32),
                        PortId(u as u32),
                        &mut budget,
                    )
                    .unwrap();
            }
            let fresh_plan = fresh.compile(&mut budget).unwrap();
            assert_eq!(plan_after.topo_order, fresh_plan.topo_order);
            assert_eq!(plan_after.total_latency_samples, fresh_plan.total_latency_samples);
            assert_eq!(plan_after.node_latencies, fresh_plan.node_latencies);
        }
    }
}

#[test]
fn pbt_delay_line_and_dry_wet_impulse_alignment() {
    let mut rng = SplitMix64::new(0x4155_4430_385f_5044);

    for _ in 0..32 {
        let mut budget = WorkBudget::default_max();
        let ch = (rand_bounded(&mut rng, 4) + 1) as usize;
        let dry_lat = rand_bounded(&mut rng, 64);
        let wet_lat = rand_bounded(&mut rng, 64);
        let total_frames = 160usize;

        let mut dry_sim = DelayLine::new(ch, dry_lat).unwrap();
        let mut wet_sim = DelayLine::new(ch, wet_lat).unwrap();

        let mut dry_in = vec![vec![0.0_f64; total_frames]; ch];
        let mut wet_in = vec![vec![0.0_f64; total_frames]; ch];
        for c in 0..ch {
            dry_in[c][0] = 1.0;
            wet_in[c][0] = 1.0;
        }
        let mut dry_delayed = vec![vec![0.0_f64; total_frames]; ch];
        let mut wet_delayed = vec![vec![0.0_f64; total_frames]; ch];
        {
            let dry_refs: Vec<&[f64]> = dry_in.iter().map(Vec::as_slice).collect();
            let mut out_refs: Vec<&mut [f64]> = dry_delayed.iter_mut().map(Vec::as_mut_slice).collect();
            dry_sim.process_block(&dry_refs, &mut out_refs, &mut budget).unwrap();
        }
        {
            let wet_refs: Vec<&[f64]> = wet_in.iter().map(Vec::as_slice).collect();
            let mut out_refs: Vec<&mut [f64]> = wet_delayed.iter_mut().map(Vec::as_mut_slice).collect();
            wet_sim.process_block(&wet_refs, &mut out_refs, &mut budget).unwrap();
        }

        let mut aligner = DryWetAligner::new(ch, dry_lat, wet_lat).unwrap();
        let aligned_pos = aligner.alignment().aligned_latency_samples as usize;
        let mut out = vec![vec![0.0_f64; total_frames]; ch];
        let dry_refs: Vec<&[f64]> = dry_delayed.iter().map(Vec::as_slice).collect();
        let wet_refs: Vec<&[f64]> = wet_delayed.iter().map(Vec::as_slice).collect();
        let mut out_refs: Vec<&mut [f64]> = out.iter_mut().map(Vec::as_mut_slice).collect();
        aligner
            .mix_blocks(&dry_refs, &wet_refs, 0.5, &mut out_refs, &mut budget)
            .unwrap();

        for ch_out in &out {
            for (f, &sample) in ch_out.iter().enumerate() {
                let expected = if f == aligned_pos { 1.0 } else { 0.0 };
                assert!((sample - expected).abs() < 1e-12, "frame {f} expected {expected}, got {sample}");
            }
        }
    }
}

#[test]
fn pbt_automation_interpolation_bounds_and_range_parity() {
    let mut rng = SplitMix64::new(0x4155_4430_385f_4155);

    for trial in 0..48 {
        let mut budget = WorkBudget::default_max();
        let n_pts = (rand_bounded(&mut rng, 12) + 2) as usize;
        let mut pts = Vec::with_capacity(n_pts);
        let mut pos = rand_bounded(&mut rng, 20);
        for i in 0..n_pts {
            let val = (rand_unit_f64(&mut rng) * 2.0 - 1.0) * 100.0;
            let curve = match rand_bounded(&mut rng, 5) {
                0 => AutomationCurve::Step,
                1 => AutomationCurve::Linear,
                2 => AutomationCurve::Exponential {
                    steepness: (rand_unit_f64(&mut rng) * 2.0 - 1.0) * 12.0,
                },
                3 => AutomationCurve::Logarithmic {
                    steepness: rand_unit_f64(&mut rng) * 50.0,
                },
                _ => AutomationCurve::CubicBezier {
                    x1: rand_unit_f64(&mut rng),
                    y1: rand_unit_f64(&mut rng),
                    x2: rand_unit_f64(&mut rng),
                    y2: rand_unit_f64(&mut rng),
                },
            };
            pts.push(AutomationPoint::new(pos, val, curve).unwrap());
            pos += rand_bounded(&mut rng, 40) + 1;
            let _ = i;
        }

        let lane = AutomationLane::from_points(0.0, &pts, &mut budget).unwrap();
        let total = (pos + 20) as usize;
        let mut range_out = vec![0.0_f64; total];
        lane.evaluate_range(0, &mut range_out, &mut budget).unwrap();

        for (s, &rv) in range_out.iter().enumerate() {
            let single = lane.evaluate_at(s as u64, &mut budget).unwrap();
            assert_eq!(rv.to_bits(), single.to_bits(), "trial {trial} sample {s}");
            assert!(rv.is_finite());
            assert_ne!(rv.to_bits(), (-0.0_f64).to_bits());

            // Verify convex-hull endpoint bound inside segment.
            let seg = pts.partition_point(|p| p.sample_pos <= s as u64);
            if seg == 0 {
                assert_eq!(rv, pts[0].value);
            } else if seg >= pts.len() {
                assert_eq!(rv, pts[pts.len() - 1].value);
            } else {
                let lo = pts[seg - 1].value.min(pts[seg].value);
                let hi = pts[seg - 1].value.max(pts[seg].value);
                assert!(rv >= lo - 1e-12 && rv <= hi + 1e-12, "trial {trial}: {rv} not in [{lo}, {hi}]");
            }
        }
    }
}

#[test]
fn pbt_warrant_u128_oracle_parity() {
    let mut rng = SplitMix64::new(0x4155_4430_385f_574f);

    for _ in 0..4_096 {
        let a = match rand_bounded(&mut rng, 6) {
            0 => 0,
            1 => u64::MAX,
            2 => u64::MAX - 1,
            3 => rand_bounded(&mut rng, 1024),
            4 => rand_bounded(&mut rng, MAX_LATENCY_SAMPLES + 100),
            _ => rng.next_u64(),
        };
        let b = match rand_bounded(&mut rng, 5) {
            0 => 0,
            1 => 1,
            2 => rand_bounded(&mut rng, 1024),
            3 => rand_bounded(&mut rng, MAX_LATENCY_SAMPLES + 100),
            _ => rng.next_u64(),
        };
        let c = rand_bounded(&mut rng, MAX_LATENCY_SAMPLES + 100);

        // 1. validate_node_budget_u64
        let node_sum = (a as u128) + (b as u128);
        let res_node = validate_node_budget_u64(a, b);
        if node_sum > u64::MAX as u128 {
            assert!(matches!(res_node, Err(RoutingError::ArithmeticOverflow { .. })));
        } else if node_sum > MAX_NODES as u128 {
            assert!(matches!(res_node, Err(RoutingError::LimitExceeded { .. })));
        } else {
            assert_eq!(res_node.unwrap().nodes, node_sum as u64);
        }

        // 2. validate_edge_budget_u64
        let res_edge = validate_edge_budget_u64(a, b);
        if node_sum > u64::MAX as u128 {
            assert!(matches!(res_edge, Err(RoutingError::ArithmeticOverflow { .. })));
        } else if node_sum > MAX_EDGES as u128 {
            assert!(matches!(res_edge, Err(RoutingError::LimitExceeded { .. })));
        } else {
            assert_eq!(res_edge.unwrap().edges, node_sum as u64);
        }

        // 3. validate_topo_step_u64
        let nc = c % (MAX_NODES as u64 + 8);
        let res_topo = validate_topo_step_u64(a, b, nc);
        if nc == 0 {
            assert!(matches!(res_topo, Err(RoutingError::InvalidParameter { .. })));
        } else if nc > MAX_NODES as u64 {
            assert!(matches!(res_topo, Err(RoutingError::LimitExceeded { .. })));
        } else if a == 0 {
            assert!(matches!(res_topo, Err(RoutingError::InvalidParameter { .. })));
        } else if b >= nc {
            assert!(matches!(res_topo, Err(RoutingError::OutOfBounds { .. })));
        } else {
            let step = res_topo.unwrap();
            assert_eq!(step.next_indegree, a - 1);
            assert_eq!(step.next_rank, b + 1);
        }

        // 4. advance_pdc_latency_u64
        let lat_sum = (a as u128) + (b as u128);
        let res_pdc = advance_pdc_latency_u64(a, b);
        if a > MAX_LATENCY_SAMPLES || b > MAX_LATENCY_SAMPLES || lat_sum > MAX_LATENCY_SAMPLES as u128 {
            assert!(matches!(res_pdc, Err(RoutingError::LimitExceeded { .. })));
        } else {
            assert_eq!(res_pdc.unwrap().samples, lat_sum as u64);
        }

        // 5. compute_branch_delay_u64
        let res_branch = compute_branch_delay_u64(c, a, b);
        if c > MAX_LATENCY_SAMPLES || a > MAX_LATENCY_SAMPLES || b > MAX_LATENCY_SAMPLES || lat_sum > MAX_LATENCY_SAMPLES as u128 {
            assert!(matches!(res_branch, Err(RoutingError::LimitExceeded { .. })));
        } else if lat_sum > c as u128 {
            assert!(matches!(res_branch, Err(RoutingError::OutOfBounds { .. })));
        } else {
            let comp = res_branch.unwrap();
            assert_eq!(comp.edge_arrival, lat_sum as u64);
            assert_eq!(comp.branch_delay, c - (lat_sum as u64));
        }

        // 6. validate_automation_segment_u64
        let pts = c % (MAX_AUTOMATION_POINTS as u64 + 8);
        let ev = rng.next_u64();
        let res_auto = validate_automation_segment_u64(a, b, ev, pts);
        if pts == 0 {
            assert!(matches!(res_auto, Err(RoutingError::InvalidParameter { .. })));
        } else if pts > MAX_AUTOMATION_POINTS as u64 {
            assert!(matches!(res_auto, Err(RoutingError::LimitExceeded { .. })));
        } else if a > b {
            assert!(matches!(res_auto, Err(RoutingError::InvalidParameter { .. })));
        } else if a == b {
            assert!(matches!(res_auto, Err(RoutingError::ZeroDivision { .. })));
        } else if ev < a || ev > b {
            assert!(matches!(res_auto, Err(RoutingError::OutOfBounds { .. })));
        } else {
            let span = res_auto.unwrap();
            assert_eq!(span.segment_len, b - a);
            assert_eq!(span.offset, ev - a);
        }

        // 7. validate_work_budget_u64
        let res_wb = validate_work_budget_u64(a, b);
        if a > MAX_WORK_BUDGET {
            assert!(matches!(res_wb, Err(RoutingError::LimitExceeded { .. })));
        } else if b > a {
            assert!(matches!(res_wb, Err(RoutingError::WorkBudgetExhausted { .. })));
        } else {
            assert_eq!(res_wb.unwrap().remaining, a - b);
        }
    }
}

#[test]
fn timed_throughput_incremental_512_node_dag_and_automation() {
    let mut budget = WorkBudget::default_max();
    let mut g = RoutingGraph::new();

    let t_start = Instant::now();
    for i in 0..MAX_NODES {
        g.add_node(
            NodeSpec::new(
                format!("n{i}"),
                (i as u64) * 4,
                vec![
                    PortSpec::audio_in("i0", 2).unwrap(),
                    PortSpec::audio_in("i1", 2).unwrap(),
                    PortSpec::audio_in("i2", 2).unwrap(),
                    PortSpec::audio_in("i3", 2).unwrap(),
                    PortSpec::audio_out("o0", 2).unwrap(),
                ],
            )
            .unwrap(),
            &mut budget,
        )
        .unwrap();
    }
    for u in 0..(MAX_NODES - 1) {
        for hop in 1..=4 {
            if u + hop < MAX_NODES {
                g.add_edge(
                    NodeId(u as u32),
                    PortId(4),
                    NodeId((u + hop) as u32),
                    PortId((hop - 1) as u32),
                    &mut budget,
                )
                .unwrap();
            }
        }
    }
    let t_build = t_start.elapsed();

    let t_compile_start = Instant::now();
    let plan = g.compile(&mut budget).unwrap();
    let t_compile = t_compile_start.elapsed();
    assert_eq!(plan.topo_order.len(), MAX_NODES);
    assert!(plan.total_latency_samples > 0);

    let lane = AutomationLane::from_points(
        0.0,
        &[
            AutomationPoint::new(
                0,
                0.0,
                AutomationCurve::CubicBezier {
                    x1: 0.42,
                    y1: 0.0,
                    x2: 0.58,
                    y2: 1.0,
                },
            )
            .unwrap(),
            AutomationPoint::new(4096, 1.0, AutomationCurve::Linear).unwrap(),
        ],
        &mut budget,
    )
    .unwrap();
    let mut out = vec![0.0_f64; 4096];
    let t_auto_start = Instant::now();
    lane.evaluate_range(0, &mut out, &mut budget).unwrap();
    let t_auto = t_auto_start.elapsed();

    println!(
        "AUD08 throughput: dag_build(512n,2042e)={t_build:?}, compile={t_compile:?}, bezier_4096={t_auto:?}"
    );
}
