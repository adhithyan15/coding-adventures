# coding-adventures-audio-routing-graph

Pure Python parity port of `AUD08` (`audio-routing-graph`): strictly headless, deterministic, zero-runtime-dependency (`dependencies = []`), zero-capability (`"capabilities": []`), zero-regex (`CWE-1333`), zero-recursion (`CWE-674`) Audio/MIDI/Sidechain DAG routing graph, automatic Plugin Delay Compensation (PDC) solver, and sample-accurate parameter automation curves.

## Architecture

```text
  Node u (latency L(u))
    ├── Audio/Midi/Sidechain edge (u -> v) ──► branch_delay = A(v) - (A(u) + L(u))
    └── Sink node s (out_degree == 0)      ──► sink_delay   = L_graph - (A(s) + L(s))

  Dry branch (D_dry) ──► DelayLine(aligned - D_dry) ──┐
                                                      ├──► (1 - mix)*dry + mix*wet
  Wet branch (D_wet) ──► DelayLine(aligned - D_wet) ──┘
```

- **Routing Graph (`graph`)**: `RoutingGraph` manages up to `MAX_NODES = 512` multi-port nodes (`MAX_PORTS_PER_NODE = 64`) and `MAX_EDGES = 4096` typed edges (`Audio -> Audio`, `Midi -> Midi`, `Sidechain -> Sidechain`, `Audio -> Sidechain`) with iterative cycle rejection, atomic `remove_node`, and deterministic min-`NodeId` Kahn topological sorting via `heapq`.
- **Automatic PDC & Alignment (`pdc`, `graph`)**: Exact longest-path latency solver (`<= MAX_LATENCY_SAMPLES = 1_048_576`), `compute_delay_buffer_frames`, multichannel `DelayLine` ring buffers, and `DryWetAligner` with 1-ULP output clamping.
- **Sample-Accurate Automation (`automation`)**: `AutomationLane` supports up to `MAX_AUTOMATION_POINTS = 65_536` monotonic breakpoints with `Step`, `Linear`, safe-clamped `Exponential` / `Logarithmic`, and bounded iterative `CubicBezier` (`<= MAX_BEZIER_ITERATIONS = 64`) curves, charging binary-search steps and solver iterations to `WorkBudget`.
- **Zero-CVE `WorkBudget` & Warrant Contract (`budget`, `error`, `warrant_ops`)**: Hardened non-rollback `WorkBudget` (`<= MAX_WORK_BUDGET = 268_435_456`) that zeros `_remaining = 0` on any exhaustion, cumulative `AllocTracker` (`<= MAX_ALLOC_BYTES = 134_217_728`), FTZ canonicalization (`1e-30`), and all 7 exact-domain `u64` operations from `audio-routing-graph.warrant`.

## Usage

```python
from audio_routing_graph import (
    AutomationCurve,
    AutomationLane,
    AutomationPoint,
    DryWetAligner,
    NodeSpec,
    PortId,
    PortSpec,
    RoutingGraph,
    WorkBudget,
)

budget = WorkBudget.default_max()
g = RoutingGraph()
src = g.add_node(NodeSpec.new("src", 0, [PortSpec.audio_out("out", 2)]), budget)
slow = g.add_node(
    NodeSpec.new("slow", 512, [PortSpec.audio_in("in", 2), PortSpec.audio_out("out", 2)]),
    budget,
)
fast = g.add_node(
    NodeSpec.new("fast", 64, [PortSpec.audio_in("in", 2), PortSpec.audio_out("out", 2)]),
    budget,
)
master = g.add_node(
    NodeSpec.new("master", 128, [PortSpec.audio_in("in_a", 2), PortSpec.audio_in("in_b", 2)]),
    budget,
)
g.add_edge(src, PortId(0), slow, PortId(0), budget)
g.add_edge(src, PortId(0), fast, PortId(0), budget)
g.add_edge(slow, PortId(1), master, PortId(0), budget)
e_fast_master = g.add_edge(fast, PortId(1), master, PortId(1), budget)

plan = g.compile(budget)
assert plan.total_latency_samples == 640
assert plan.edge_delay(e_fast_master).branch_delay_samples == 448

aligner = DryWetAligner.new(2, 0, 3)
assert aligner.alignment().dry_delay_samples == 3

lane = AutomationLane.from_points(
    0.0,
    [
        AutomationPoint(0, 0.0, AutomationCurve.CubicBezier(0.42, 0.0, 0.58, 1.0)),
        AutomationPoint(100, 1.0, AutomationCurve.Linear),
    ],
    budget,
)
assert abs(lane.evaluate_at(50, budget) - 0.5) < 1e-9
```
