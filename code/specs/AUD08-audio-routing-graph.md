# AUD08 — Headless Audio/MIDI/Sidechain Routing Graph, PDC Solver & Sample-Accurate Automation (`audio-routing-graph`)

**Status**: V1 specification (`audio-routing-graph` Rust crate).

**Scope**: Strictly headless (zero UI widgets), pure, deterministic, `#![forbid(unsafe_code)]`, `#![warn(rust_2018_idioms)]`, zero-capability (`"capabilities": []`) general DAG Audio/MIDI/Sidechain routing graph, automatic Plugin Delay Compensation (PDC) solver with delay-line/dry-wet alignment helpers, and sample-accurate parameter automation curves:

1. **Bounded Domain & Numeric Hygiene (`src/error.rs`, `src/budget.rs`)**:
   - Upfront security caps against resource exhaustion (**CWE-400 / CWE-789**):
     - `MAX_NODES = 512`
     - `MAX_EDGES = 4096`
     - `MAX_PORTS_PER_NODE = 64`
     - `MIN_CHANNELS = 1`, `MAX_CHANNELS = 16`
     - `MAX_LATENCY_SAMPLES = 1_048_576` (`2^20`, per-node latency and maximum total graph latency / delay-line length)
     - `MAX_AUTOMATION_POINTS = 65_536` (per automation lane)
     - `MAX_RENDER_BLOCK_FRAMES = 65_536`
     - `MAX_BEZIER_ITERATIONS = 64` (bounded Newton-Raphson + bisection fallback, **CWE-835**)
     - `MAX_WORK_BUDGET = 268_435_456` (`2^28`)
     - `MAX_ALLOC_BYTES = 134_217_728` (`128 MiB` cumulative tracked allocation cap across graph structures, delay lines, and automation lanes)
     - `MAX_SAMPLE_AMPLITUDE = 1.0e6`, `MAX_AUTOMATION_VALUE = 1.0e6`, `SUBNORMAL_THRESHOLD = 1.0e-30`
   - Every floating-point input validates `.is_finite()`, rejects non-finite `NaN` / `±Inf` and out-of-range magnitudes, and flushes `-0.0` and subnormal magnitudes (`|x| < SUBNORMAL_THRESHOLD`) to `+0.0` (FTZ canonicalization, **CWE-20**).
   - Checked `u64` / `u128` / `usize` arithmetic before every index calculation, latency sum, and heap allocation (**CWE-190 / CWE-191 / CWE-789**).
   - Zero recursion (**CWE-674**): all cycle checks, Kahn topological sorting, longest-path PDC solving, and CubicBezier root solving are purely iterative.
   - `WorkBudget`: direct `&mut WorkBudget` charging with upfront `check_available` before scans or allocations; spent work is permanently deducted and never rolled back on `Err` (**CWE-400 / CWE-407**).
   - Zero `O(N^2)` full-graph clones on incremental edits or evaluations: graph mutations validate preconditions and check cycle reachability iteratively in-place without cloning existing node/edge payloads.

2. **General DAG Audio/MIDI/Sidechain Routing Graph (`src/graph.rs`)**:
   - Multi-port typed nodes (`NodeId`, `NodeSpec`) declaring bounded `PortSpec { name, kind, direction, channels }` (`PortKind::{Audio, Midi, Sidechain}`, `PortDirection::{Input, Output}`).
   - Typed edges (`EdgeId`, `EdgeSpec`) connecting compatible output-to-input ports (`Audio -> Audio`, `Midi -> Midi`, `Sidechain -> Sidechain`, and explicit `Audio -> Sidechain` sidechain taps).
   - Rejects self-loops, duplicate `(src_node, src_port, dst_node, dst_port)` edges, incompatible port directions/kinds, missing nodes/ports, and cycles fail-closed atomically (leaving graph state unchanged on `Err`).
   - Deterministic **iterative** Kahn topological sort using a min-heap (`BinaryHeap<Reverse<NodeId>>`) so zero-indegree ties always break deterministically by ascending `NodeId`.

3. **Automatic Plugin Delay Compensation (`src/pdc.rs`, `src/graph.rs`)**:
   - Exact longest-path latency solver over topological order using checked `u64` / `u128` arithmetic:
     - Source arrival latency: $A(u) = 0$ if $\text{in\_edges}(u) = \emptyset$, else $\max_{(p \to u) \in E} \big(A(p) + L(p)\big)$
     - Output latency: $O(u) = A(u) + L(u) \le \text{MAX\_LATENCY\_SAMPLES}$
     - Total graph latency: $L_{\text{graph}} = \max_{u \in V} O(u)$ (or $0$ if empty)
     - Per-edge delay compensation: $\text{branch\_delay}(u \to v) = A(v) - \big(A(u) + L(u)\big) \ge 0$
     - Per-sink output compensation (for sink nodes with out-degree $0$): $\text{sink\_delay}(s) = L_{\text{graph}} - O(s) \ge 0$
   - Deterministic delay-buffer sizing (`compute_delay_buffer_frames`), bounded multichannel `DelayLine` ring buffers tracked against `MAX_ALLOC_BYTES`, and `DryWetAlignment` / `DryWetAligner` helpers for exact parallel dry/wet phase alignment.

4. **Sample-Accurate Automation Curves (`src/automation.rs`)**:
   - `AutomationLane`: up to `MAX_AUTOMATION_POINTS = 65_536` breakpoints `(sample_pos: u64, value: f64, curve: AutomationCurve)` in monotonic non-decreasing `sample_pos` order.
   - Supported curves:
     - `Step`: sample-and-hold on `[p0.sample_pos, p1.sample_pos)`
     - `Linear`: exact normalized linear ramp
     - `Exponential { steepness }`: safe-clamped zero-crossing-safe normalized exponential shape `(exp(k * u) - 1) / (exp(k) - 1)` (`k` finite, clamped to `[-20.0, 20.0]`, linear fallback for `|k| < 1e-6`)
     - `Logarithmic { steepness }`: safe-clamped zero-crossing-safe normalized logarithmic shape `ln(1 + k * u) / ln(1 + k)` (`k` finite `>= 0.0`, clamped to `[0.0, 100.0]`, linear fallback for `k < 1e-6`)
     - `CubicBezier { x1, y1, x2, y2 }`: control points in `[0.0, 1.0]`, solved iteratively for $x(t) = u$ via bounded Newton-Raphson with bracketed bisection fallback (`<= MAX_BEZIER_ITERATIONS = 64`).
   - Sample-accurate `evaluate_at(sample_pos, &mut WorkBudget)` and zero-allocation `evaluate_range(start_sample, out, &mut WorkBudget)`.

5. **Exact-Domain Warrant Contract (`code/specs/audio-routing-graph.warrant`)**:
   Seven pure `u64` validation and PDC/topology/automation operations formalized in Warrant v1 and bound via `evidence.bindings`:
   1. `validate_node_budget_u64(current_nodes, delta_nodes) -> Result<NodeCount, RoutingError>`
   2. `validate_edge_budget_u64(current_edges, delta_edges) -> Result<EdgeCount, RoutingError>`
   3. `validate_topo_step_u64(remaining_indegree, popped_rank, node_count) -> Result<TopoStep, RoutingError>`
   4. `advance_pdc_latency_u64(src_arrival, src_latency) -> Result<LatencySamples, RoutingError>`
   5. `compute_branch_delay_u64(target_arrival, src_arrival, src_latency) -> Result<BranchCompensation, RoutingError>`
   6. `validate_automation_segment_u64(start_sample, end_sample, eval_sample, point_count) -> Result<AutomationSpan, RoutingError>`
   7. `validate_work_budget_u64(remaining, requested) -> Result<BudgetRemaining, RoutingError>`

## Relationship to Existing Specs

`AUD08` sits alongside `AUD01` (`audio-edit-core`) and `DAW02` (`daw-mixer`), providing a standalone, zero-dependency, `WorkBudget`-enforced general DAG routing, PDC, and CubicBezier automation engine without touching `dsp-filters/` or legacy `audio-mixer-realtime/`.

## CWE Hardening Summary

| Constant | Value | Purpose / CWE |
|---|---|---|
| `MAX_NODES` | `512` | Maximum nodes in a `RoutingGraph` (**CWE-400**) |
| `MAX_EDGES` | `4096` | Maximum directed edges in a `RoutingGraph` (**CWE-400**) |
| `MAX_PORTS_PER_NODE` | `64` | Maximum ports declared per node (**CWE-400**) |
| `MAX_CHANNELS` | `16` | Maximum channels per audio port / `DelayLine` (**CWE-400**) |
| `MAX_LATENCY_SAMPLES` | `1048576` | Maximum per-node and total graph PDC latency in samples (**CWE-400 / CWE-190**) |
| `MAX_AUTOMATION_POINTS` | `65536` | Maximum breakpoints per `AutomationLane` (**CWE-400**) |
| `MAX_RENDER_BLOCK_FRAMES` | `65536` | Maximum frames per `DelayLine` / `AutomationLane` block call (**CWE-400**) |
| `MAX_BEZIER_ITERATIONS` | `64` | Maximum Newton/bisection iterations for `CubicBezier` (**CWE-835**) |
| `MAX_WORK_BUDGET` | `268435456` | Maximum work units per `WorkBudget` (**CWE-400 / CWE-407**) |
| `MAX_ALLOC_BYTES` | `134217728` | Cumulative tracked allocation cap in bytes (`128 MiB`) (**CWE-789**) |
| `SUBNORMAL_THRESHOLD` | `1.0e-30` | FTZ threshold for canonicalizing subnormals and `-0.0` (**CWE-20**) |
