# @coding-adventures/audio-routing-graph

Pure, deterministic, zero-dependency, zero-CVE TypeScript headless Audio/MIDI/Sidechain routing graph, automatic Plugin Delay Compensation (PDC) solver, and sample-accurate automation curves (`AUD08`).

## Features

- **Bounded Domain, Numeric Hygiene & `WorkBudget` (`error.ts`, `budget.ts`)**: All `AUD08` resource caps (`MAX_NODES = 512`, `MAX_EDGES = 4096`, `MAX_PORTS_PER_NODE = 64`, `MAX_CHANNELS = 16`, `MAX_LATENCY_SAMPLES = 1048576`, `MAX_AUTOMATION_POINTS = 65536`, `MAX_RENDER_BLOCK_FRAMES = 65536`, `MAX_BEZIER_ITERATIONS = 64`, `MAX_WORK_BUDGET = 268435456`, `MAX_ALLOC_BYTES = 134217728`, `SUBNORMAL_THRESHOLD = 1e-30`), fail-closed `RoutingError` taxonomy, `AllocTracker`, `WeakSet`-authenticated `WorkBudget` (zeroed on exhaustion, never rolled back), prototype-pollution guards (`assertPlainRecord`, `readOwnProp`, `copyDenseArray`, `isRealUint8Array`, `isRealFloat64Array`), and FTZ canonicalization (`-0.0` and `|x| < 1e-30` to `+0.0`).
- **Exact-Domain Warrant v1 Operations (`warrant_ops.ts`)**: All 7 pure `bigint` (`U64`) operations (`validateNodeBudgetU64`, `validateEdgeBudgetU64`, `validateTopoStepU64`, `advancePdcLatencyU64`, `computeBranchDelayU64`, `validateAutomationSegmentU64`, `validateWorkBudgetU64`).
- **General DAG Audio/MIDI/Sidechain Routing Graph (`graph.ts`)**: Multi-port typed nodes (`Audio`, `Midi`, `Sidechain`, including explicit `Audio -> Sidechain` taps), iterative cycle rejection (`CWE-674`), atomic `removeNode`/`removeEdge` with `cachedPlan()` invalidation, deterministic iterative Kahn topological sort with min-`NodeId` tie-breaking, and exact longest-path PDC solver.
- **Automatic Plugin Delay Compensation (`pdc.ts`)**: `computeDelayBufferFrames`, `computeDryWetAlignment`, bounded multichannel `DelayLine` ring buffers tracked against `MAX_ALLOC_BYTES`, and `DryWetAligner` with 1-ULP clamping and disjoint output buffer checks.
- **Sample-Accurate Automation Curves (`automation.ts`)**: `AutomationLane` supporting up to `MAX_AUTOMATION_POINTS` monotonic breakpoints with `Step`, `Linear`, safe-clamped `Exponential` and `Logarithmic`, and bounded iterative `CubicBezier` (`<= MAX_BEZIER_ITERATIONS = 64`) curves, binary search `evaluateAt`, and staged `evaluateRange`.

## Usage

```ts
import {
  AutomationCurve,
  AutomationLane,
  AutomationPoint,
  DryWetAligner,
  NodeSpec,
  PortId,
  PortSpec,
  RoutingGraph,
  WorkBudget,
} from "@coding-adventures/audio-routing-graph";

const budget = WorkBudget.defaultMax();
const graph = new RoutingGraph();

const src = graph.addNode(
  NodeSpec.new("src", 0, [PortSpec.audioOut("out", 2)]),
  budget,
);
const fx = graph.addNode(
  NodeSpec.new("fx", 128, [
    PortSpec.audioIn("in", 2),
    PortSpec.audioOut("out", 2),
  ]),
  budget,
);
graph.addEdge(src, new PortId(0), fx, new PortId(0), budget);

const plan = graph.compile(budget);
console.log(plan.totalLatencySamples); // 128

const aligner = DryWetAligner.new(2, 0, 3);
const lane = AutomationLane.fromPoints(
  0.0,
  [
    AutomationPoint.new(0, 0.0, AutomationCurve.cubicBezier(0.42, 0.0, 0.58, 1.0)),
    AutomationPoint.new(100, 1.0, AutomationCurve.Linear),
  ],
  budget,
);
console.log(lane.evaluateAt(50, budget));
```
