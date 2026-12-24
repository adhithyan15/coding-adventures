# Changelog

## 0.1.0

- Initial TypeScript implementation of `AUD08` (`@coding-adventures/audio-routing-graph`).
- Implemented `src/error.ts` and `src/budget.ts` with all `AUD08` caps (`MAX_NODES = 512`, `MAX_EDGES = 4096`, `MAX_PORTS_PER_NODE = 64`, `MAX_CHANNELS = 16`, `MAX_LATENCY_SAMPLES = 1048576`, `MAX_AUTOMATION_POINTS = 65536`, `MAX_RENDER_BLOCK_FRAMES = 65536`, `MAX_BEZIER_ITERATIONS = 64`, `MAX_WORK_BUDGET = 268435456`, `MAX_ALLOC_BYTES = 134217728`, `SUBNORMAL_THRESHOLD = 1e-30`), `RoutingError`, `AllocTracker`, hardened `WorkBudget` (`WeakSet` brand, `limit <= MAX_WORK_BUDGET`, zeroed on exhaustion, no rollback), `assertPlainRecord`, `readOwnProp`, `copyDenseArray`, `isRealUint8Array`, `isRealFloat64Array`, and `Number.isFinite` + FTZ canonicalization.
- Implemented `src/warrant_ops.ts` with all 7 `bigint` (`U64`) Warrant v1 operations (`validateNodeBudgetU64`, `validateEdgeBudgetU64`, `validateTopoStepU64`, `advancePdcLatencyU64`, `computeBranchDelayU64`, `validateAutomationSegmentU64`, `validateWorkBudgetU64`).
- Implemented `src/graph.ts` (`RoutingGraph`, `NodeId`, `PortId`, `EdgeId`, `PortSpec`, `NodeSpec`, `EdgeSpec`, `NodeRecord`, `PdcNodeLatency`, `PdcEdgeDelay`, `RoutingPlan`) with iterative Kahn topological sort using a min-`NodeId` tie-breaking binary heap, strict cycle rejection, atomic `removeNode`/`removeEdge` with `cachedPlan()` invalidation, and exact longest-path PDC solver.
- Implemented `src/pdc.ts` (`computeDelayBufferFrames`, `computeDryWetAlignment`, `DelayLine`, `DryWetAlignment`, `DryWetAligner`) with 1-ULP clamping, `AllocTracker` integration, and disjoint output buffer checks.
- Implemented `src/automation.ts` (`AutomationCurve`, `AutomationPoint`, `AutomationLane`, `interpolateSegment`) supporting `Step`, `Linear`, `Exponential`, `Logarithmic`, and bounded iterative `CubicBezier` (`<= MAX_BEZIER_ITERATIONS`).
- Added byte-identical `audio-routing-graph.warrant`, `required_capabilities.json` (`capabilities: []`), unit tests, zero-CVE hostile-input tests, and deterministic `SplitMix64` property-based tests.
