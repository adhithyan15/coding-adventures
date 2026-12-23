# audio-routing-graph

Pure, deterministic, `#![forbid(unsafe_code)]`, `#![warn(rust_2018_idioms)]`, zero-capability (`"capabilities": []`) Rust crate implementing **AUD08**: a headless general DAG Audio/MIDI/Sidechain routing graph, automatic Plugin Delay Compensation (PDC) solver, bounded delay-line & dry/wet alignment helpers, and sample-accurate parameter automation curves.

## Features

- **General DAG Audio/MIDI/Sidechain Routing (`graph`)**:
  - [`RoutingGraph`] manages up to `MAX_NODES = 512` multi-port nodes and `MAX_EDGES = 4096` typed edges (`Audio`, `Midi`, `Sidechain`) with strict port compatibility, duplicate-edge rejection, iterative cycle checking (zero recursion, **CWE-674**), zero `O(N^2)` full-graph clones on incremental edits, and deterministic min-`NodeId` Kahn topological sorting.
- **Automatic Plugin Delay Compensation (`pdc`, `graph`)**:
  - Exact longest-path latency solver (`<= MAX_LATENCY_SAMPLES = 1_048_576`) computing per-node arrival latency, total graph latency, per-edge branch delay compensation (`target_arrival - (src_arrival + src_latency)`), per-sink alignment delay, bounded multichannel [`DelayLine`] ring buffers, and [`DryWetAligner`].
- **Sample-Accurate Automation Curves (`automation`)**:
  - [`AutomationLane`] stores up to `MAX_AUTOMATION_POINTS = 65_536` monotonic breakpoints supporting `Step`, `Linear`, safe-clamped `Exponential` / `Logarithmic`, and bounded iterative `CubicBezier` (`<= MAX_BEZIER_ITERATIONS = 64`, **CWE-835**) with FTZ canonicalization (`1.0e-30`) and non-finite rejection (**CWE-20**).
- **Zero-CVE `WorkBudget` & Memory Discipline (`budget`, `error`)**:
  - Direct `&mut WorkBudget` charging (spent work is never rolled back on `Err`), upfront `check_available` before scans or allocations, and cumulative `MAX_ALLOC_BYTES` (`128 MiB`) tracking.

## Example

```rust
use audio_routing_graph::{
    AutomationCurve, AutomationLane, AutomationPoint, NodeSpec, PortId, PortSpec, RoutingGraph,
    WorkBudget,
};

let mut budget = WorkBudget::default_max();
let mut graph = RoutingGraph::new();
let src = graph
    .add_node(
        NodeSpec::new("src", 0, vec![PortSpec::audio_out("out", 2).unwrap()]).unwrap(),
        &mut budget,
    )
    .unwrap();
let fx = graph
    .add_node(
        NodeSpec::new(
            "fx",
            256,
            vec![
                PortSpec::audio_in("in", 2).unwrap(),
                PortSpec::audio_out("out", 2).unwrap(),
            ],
        )
        .unwrap(),
        &mut budget,
    )
    .unwrap();
let _edge = graph.add_edge(src, PortId(0), fx, PortId(0), &mut budget).unwrap();
let plan = graph.compile(&mut budget).unwrap();
assert_eq!(plan.total_latency_samples, 256);

let lane = AutomationLane::from_points(
    0.0,
    &[
        AutomationPoint::new(0, 0.0, AutomationCurve::Linear).unwrap(),
        AutomationPoint::new(100, 1.0, AutomationCurve::Linear).unwrap(),
    ],
    &mut budget,
)
.unwrap();
assert_eq!(lane.evaluate_at(50, &mut budget).unwrap(), 0.5);
```

## Assurance & Verification

`audio-routing-graph` adopts `VER01` / `VER04h` / `VER15`:
- Pure computation (`required_capabilities.json` declares `[]`, verified by `ca-capability-analyzer`, `effect_certificate.json`, and `tests/runtime_capability.rs`).
- Formal specification in `code/specs/audio-routing-graph.warrant` (mirrored byte-identically at `audio-routing-graph.warrant`), bound via `evidence.bindings`, verified by `tests/warrant_evidence.rs`, `warrant_negctl.py`, `warrant-oracle check`, and `assurance_report.json`.
