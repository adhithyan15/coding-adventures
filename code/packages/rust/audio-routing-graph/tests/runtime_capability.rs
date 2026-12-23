//! VER08b runtime capability conformance for `audio-routing-graph`.
//!
//! `required_capabilities.json` declares `"capabilities": []` (pure
//! computation). This test proves it at run time: the full public API is
//! exercised inside a process sandboxed to the minimal armed baseline.
//!
//! On non-Linux hosts (including Windows) the gate reports `NOT-LIVE` (RCG010);
//! set `RCG_STRICT=1` on Linux to turn not-live into failure.

use audio_routing_graph::{
    advance_pdc_latency_u64, compute_branch_delay_u64, compute_delay_buffer_frames,
    compute_dry_wet_alignment, validate_automation_segment_u64, validate_edge_budget_u64,
    validate_node_budget_u64, validate_topo_step_u64, validate_work_budget_u64, AutomationCurve,
    AutomationLane, AutomationPoint, DelayLine, DryWetAligner, NodeSpec, PortId, PortSpec,
    RoutingGraph, WorkBudget,
};
use capability_runtime_conformance::{
    run_package_gate, Check, Exercise, GateConfig, PolicyOptions, Rings,
};
use std::path::PathBuf;

fn check(name: &str, ok: bool) -> Check {
    Check {
        name: name.to_string(),
        ok,
    }
}

fn prepare() -> Exercise {
    Box::new(move || {
        let mut checks = Vec::new();

        checks.push(check(
            "warrant integer ops valid & hostile",
            validate_node_budget_u64(10, 5)
                .map(|n| n.nodes == 15)
                .unwrap_or(false)
                && validate_edge_budget_u64(100, 20)
                    .map(|e| e.edges == 120)
                    .unwrap_or(false)
                && validate_topo_step_u64(2, 1, 8)
                    .map(|t| t.next_indegree == 1 && t.next_rank == 2)
                    .unwrap_or(false)
                && advance_pdc_latency_u64(256, 128)
                    .map(|l| l.samples == 384)
                    .unwrap_or(false)
                && compute_branch_delay_u64(512, 128, 64)
                    .map(|b| b.edge_arrival == 192 && b.branch_delay == 320)
                    .unwrap_or(false)
                && validate_automation_segment_u64(100, 200, 150, 4)
                    .map(|a| a.segment_len == 100 && a.offset == 50)
                    .unwrap_or(false)
                && validate_work_budget_u64(1000, 250)
                    .map(|w| w.remaining == 750)
                    .unwrap_or(false)
                && compute_delay_buffer_frames(128, 64) == Ok(192)
                && compute_dry_wet_alignment(0, 128).is_ok(),
        ));

        let mut budget = WorkBudget::default_max();
        let mut g = RoutingGraph::new();
        let n0 = g
            .add_node(
                NodeSpec::new(
                    "synth",
                    0,
                    vec![
                        PortSpec::midi_in("midi_in").unwrap(),
                        PortSpec::audio_out("out", 2).unwrap(),
                    ],
                )
                .unwrap(),
                &mut budget,
            )
            .unwrap();
        let n1 = g
            .add_node(
                NodeSpec::new(
                    "comp",
                    128,
                    vec![
                        PortSpec::audio_in("in", 2).unwrap(),
                        PortSpec::sidechain_in("sc", 2).unwrap(),
                        PortSpec::audio_out("out", 2).unwrap(),
                    ],
                )
                .unwrap(),
                &mut budget,
            )
            .unwrap();
        let e0 = g.add_edge(n0, PortId(1), n1, PortId(0), &mut budget).unwrap();
        let plan_ok = g
            .compile(&mut budget)
            .map(|p| {
                p.total_latency_samples == 128
                    && p.edge_delay(e0)
                        .map(|d| d.branch_delay_samples == 0)
                        .unwrap_or(false)
            })
            .unwrap_or(false);

        let mut line = DelayLine::new(2, 4).unwrap();
        let in_l = [1.0, 2.0, 3.0, 4.0];
        let in_r = [-1.0, -2.0, -3.0, -4.0];
        let mut out_l = [0.0; 4];
        let mut out_r = [0.0; 4];
        let delay_ok = line
            .process_block(&[&in_l, &in_r], &mut [&mut out_l, &mut out_r], &mut budget)
            .is_ok();

        let mut aligner = DryWetAligner::new(2, 0, 4).unwrap();
        let align_ok = aligner
            .mix_blocks(
                &[&in_l, &in_r],
                &[&in_l, &in_r],
                0.5,
                &mut [&mut out_l, &mut out_r],
                &mut budget,
            )
            .is_ok();

        let lane = AutomationLane::from_points(
            0.0,
            &[
                AutomationPoint::new(
                    0,
                    0.0,
                    AutomationCurve::CubicBezier {
                        x1: 0.4,
                        y1: 0.0,
                        x2: 0.6,
                        y2: 1.0,
                    },
                )
                .unwrap(),
                AutomationPoint::new(100, 1.0, AutomationCurve::Linear).unwrap(),
            ],
            &mut budget,
        )
        .unwrap();
        let auto_ok = lane.evaluate_at(50, &mut budget).is_ok();

        checks.push(check(
            "graph PDC, delay line, dry/wet aligner, and automation lifecycle",
            plan_ok && delay_ok && align_ok && auto_ok,
        ));

        checks
    })
}

fn main() {
    let evidence_dir = option_env!("CARGO_TARGET_TMPDIR")
        .map(PathBuf::from)
        .map(|dir| dir.join("capability-runtime"));
    let config = GateConfig {
        package: "rust/audio-routing-graph",
        manifest_json: include_str!("../required_capabilities.json"),
        evidence_dir,
        prepare,
        options: PolicyOptions::default(),
        rings: Rings::ALL,
    };
    std::process::exit(run_package_gate(&config));
}
