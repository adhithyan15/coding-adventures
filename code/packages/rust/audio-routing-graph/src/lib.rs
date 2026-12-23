//! # Headless Audio/MIDI/Sidechain Routing Graph, PDC & Automation (`AUD08`)
//!
//! `audio-routing-graph` provides a pure, deterministic, `#![forbid(unsafe_code)]`,
//! `#![warn(rust_2018_idioms)]`, zero-capability (`"capabilities": []`) engine
//! for DAW signal-routing graphs, automatic Plugin Delay Compensation (PDC),
//! and sample-accurate parameter automation curves:
//!
//! - **General DAG Audio/MIDI/Sidechain Routing (`graph`)**: [`RoutingGraph`]
//!   manages up to [`MAX_NODES`] (`512`) multi-port nodes and [`MAX_EDGES`]
//!   (`4096`) typed edges (`Audio`, `Midi`, `Sidechain`) with iterative cycle
//!   rejection, deterministic min-`NodeId` Kahn topological sorting, and zero
//!   `O(N^2)` full-graph clones on incremental edits.
//! - **Automatic Plugin Delay Compensation (`pdc`, `graph`)**: Exact
//!   longest-path latency solver (`<= MAX_LATENCY_SAMPLES = 1_048_576`)
//!   computing per-node arrival latency, total graph latency, per-edge branch
//!   delay compensation (`target_arrival - (src_arrival + src_latency)`),
//!   per-sink alignment delay, bounded [`DelayLine`] ring buffers, and
//!   [`DryWetAligner`] helpers.
//! - **Sample-Accurate Automation Curves (`automation`)**: [`AutomationLane`]
//!   supports up to [`MAX_AUTOMATION_POINTS`] (`65_536`) monotonic breakpoints
//!   with `Step`, `Linear`, safe-clamped `Exponential` / `Logarithmic`, and
//!   bounded iterative `CubicBezier` (`<= MAX_BEZIER_ITERATIONS = 64`) curves.
//! - **Zero-CVE `WorkBudget` & Memory Discipline (`budget`, `error`)**: Direct
//!   `&mut WorkBudget` charging (never rolled back on `Err`), upfront
//!   `check_available`, and cumulative [`MAX_ALLOC_BYTES`] tracking.
//! - **Exact-Domain Warrant Contract (`warrant_ops`)**: 7 pure `u64` operations
//!   formalized in `code/specs/audio-routing-graph.warrant`.

#![forbid(unsafe_code)]
#![warn(rust_2018_idioms)]

pub mod automation;
pub mod budget;
pub mod capabilities;
pub mod error;
pub mod graph;
pub mod pdc;
pub mod warrant_ops;

pub use automation::{interpolate_segment, AutomationCurve, AutomationLane, AutomationPoint};
pub use budget::WorkBudget;
pub use error::{
    canonicalize_f64, checked_alloc_bytes, flush_ftz_f64, validate_channel_count, AllocTracker,
    RoutingError, MAX_ALLOC_BYTES, MAX_AUTOMATION_POINTS, MAX_AUTOMATION_VALUE,
    MAX_BEZIER_ITERATIONS, MAX_CHANNELS, MAX_EDGES, MAX_GAIN, MAX_LABEL_BYTES, MAX_LATENCY_SAMPLES,
    MAX_NODES, MAX_PORTS_PER_NODE, MAX_RENDER_BLOCK_FRAMES, MAX_SAMPLE_AMPLITUDE, MAX_WORK_BUDGET,
    MIN_CHANNELS, SUBNORMAL_THRESHOLD,
};
pub use graph::{
    EdgeId, EdgeSpec, NodeId, NodeRecord, NodeSpec, PdcEdgeDelay, PdcNodeLatency, PortDirection,
    PortId, PortKind, PortSpec, RoutingGraph, RoutingPlan,
};
pub use pdc::{compute_delay_buffer_frames, compute_dry_wet_alignment, DelayLine, DryWetAligner, DryWetAlignment};
pub use warrant_ops::{
    advance_pdc_latency_u64, compute_branch_delay_u64, validate_automation_segment_u64,
    validate_edge_budget_u64, validate_node_budget_u64, validate_topo_step_u64,
    validate_work_budget_u64, AutomationSpan, BranchCompensation, BudgetRemaining, EdgeCount,
    LatencySamples, NodeCount, TopoStep,
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diamond_dag_kahn_tie_break_and_pdc_alignment() {
        let mut g = RoutingGraph::new();
        let mut budget = WorkBudget::default_max();

        // Source (L=0) -> Fast branch (L=64) & Slow branch (L=512) -> Master (L=128)
        let src = g
            .add_node(
                NodeSpec::new("src", 0, vec![PortSpec::audio_out("out", 2).unwrap()]).unwrap(),
                &mut budget,
            )
            .unwrap();
        let slow = g
            .add_node(
                NodeSpec::new(
                    "slow",
                    512,
                    vec![
                        PortSpec::audio_in("in", 2).unwrap(),
                        PortSpec::audio_out("out", 2).unwrap(),
                    ],
                )
                .unwrap(),
                &mut budget,
            )
            .unwrap();
        let fast = g
            .add_node(
                NodeSpec::new(
                    "fast",
                    64,
                    vec![
                        PortSpec::audio_in("in", 2).unwrap(),
                        PortSpec::audio_out("out", 2).unwrap(),
                    ],
                )
                .unwrap(),
                &mut budget,
            )
            .unwrap();
        let master = g
            .add_node(
                NodeSpec::new(
                    "master",
                    128,
                    vec![
                        PortSpec::audio_in("in_a", 2).unwrap(),
                        PortSpec::audio_in("in_b", 2).unwrap(),
                    ],
                )
                .unwrap(),
                &mut budget,
            )
            .unwrap();

        let e_src_slow = g
            .add_edge(src, PortId(0), slow, PortId(0), &mut budget)
            .unwrap();
        let e_src_fast = g
            .add_edge(src, PortId(0), fast, PortId(0), &mut budget)
            .unwrap();
        let e_slow_master = g
            .add_edge(slow, PortId(1), master, PortId(0), &mut budget)
            .unwrap();
        let e_fast_master = g
            .add_edge(fast, PortId(1), master, PortId(1), &mut budget)
            .unwrap();

        let plan = g.compile(&mut budget).unwrap();
        // Deterministic tie-break: slow (NodeId(1)) before fast (NodeId(2))
        assert_eq!(plan.topo_order, vec![src, slow, fast, master]);
        assert_eq!(plan.total_latency_samples, 640);
        assert_eq!(plan.node_latency(master).unwrap().arrival_latency_samples, 512);
        assert_eq!(plan.edge_delay(e_src_slow).unwrap().branch_delay_samples, 0);
        assert_eq!(plan.edge_delay(e_src_fast).unwrap().branch_delay_samples, 0);
        assert_eq!(plan.edge_delay(e_slow_master).unwrap().branch_delay_samples, 0);
        assert_eq!(
            plan.edge_delay(e_fast_master).unwrap().branch_delay_samples,
            448
        );
    }

    #[test]
    fn delay_line_dry_wet_and_automation_roundtrip() {
        let mut budget = WorkBudget::default_max();
        let mut aligner = DryWetAligner::new(2, 0, 3).unwrap();
        assert_eq!(aligner.alignment().dry_delay_samples, 3);
        assert_eq!(aligner.alignment().wet_delay_samples, 0);

        let dry_l = [1.0, 2.0, 3.0, 4.0, 5.0];
        let dry_r = [-1.0, -2.0, -3.0, -4.0, -5.0];
        let wet_l = [0.5; 5];
        let wet_r = [-0.5; 5];
        let mut out_l = [0.0; 5];
        let mut out_r = [0.0; 5];
        aligner
            .mix_blocks(
                &[&dry_l, &dry_r],
                &[&wet_l, &wet_r],
                0.5,
                &mut [&mut out_l, &mut out_r],
                &mut budget,
            )
            .unwrap();
        // Samples 0..3 of dry are delayed (0.0), samples 3..5 output 1.0, 2.0.
        assert_eq!(out_l, [0.25, 0.25, 0.25, 0.75, 1.25]);
        assert_eq!(out_r, [-0.25, -0.25, -0.25, -0.75, -1.25]);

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
                AutomationPoint::new(100, 1.0, AutomationCurve::Linear).unwrap(),
            ],
            &mut budget,
        )
        .unwrap();
        let mid = lane.evaluate_at(50, &mut budget).unwrap();
        assert!((mid - 0.5).abs() < 1e-9, "mid={mid}");
    }
}
