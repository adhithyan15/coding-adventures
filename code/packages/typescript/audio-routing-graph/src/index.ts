/**
 * `@coding-adventures/audio-routing-graph` (`AUD08`)
 *
 * Pure, deterministic, zero-dependency, zero-CVE TypeScript engine for:
 * - **Domain Bounds, Numeric Hygiene & Allocation Tracking** (`error`)
 * - **Hardened Non-Rollback `WorkBudget`** (`budget`)
 * - **Exact-Domain Warrant v1 `U64` Operations** (`warrant_ops`)
 * - **General DAG Audio/MIDI/Sidechain Routing Graph & Longest-Path PDC** (`graph`)
 * - **Multichannel Delay Lines & Dry/Wet Phase Alignment** (`pdc`)
 * - **Sample-Accurate Parameter Automation Curves** (`automation`)
 */

export {
  MAX_ALLOC_BYTES,
  MAX_AUTOMATION_POINTS,
  MAX_AUTOMATION_VALUE,
  MAX_BEZIER_ITERATIONS,
  MAX_CHANNELS,
  MAX_EDGES,
  MAX_GAIN,
  MAX_LABEL_BYTES,
  MAX_LATENCY_SAMPLES,
  MAX_NODES,
  MAX_PORTS_PER_NODE,
  MAX_RENDER_BLOCK_FRAMES,
  MAX_SAMPLE_AMPLITUDE,
  MAX_WORK_BUDGET,
  MIN_CHANNELS,
  SUBNORMAL_THRESHOLD,
  U32_MAX,
  U64_MAX,
  AllocTracker,
  RoutingError,
  assertAllocTracker,
  assertDisjointOutputBuffers,
  assertPlainRecord,
  canonicalizeF64,
  checkedAllocBytes,
  copyDenseArray,
  flushFtzF64,
  isRealFloat64Array,
  isRealUint8Array,
  readOwnProp,
  safeFormatValue,
  safeText,
  snapshotSampleSequence,
  validateChannelCount,
  validateDenseArrayHeader,
  validateFiniteF64,
  validateLabel,
  validateMutableSampleBuffer,
  validateMutableSampleBufferHeader,
  validateNonNegSafeInt,
  validateSampleSequenceHeader,
  validateU32,
  validateU64,
  validateU64OrSafeInt,
  type RoutingErrorCode,
  type RoutingErrorDetails,
  type RoutingErrorKind,
} from "./error.js";

export {
  WorkBudget,
  assertWorkBudget,
  resolveWorkBudget,
} from "./budget.js";

export {
  advancePdcLatencyU64,
  computeBranchDelayU64,
  validateAutomationSegmentU64,
  validateEdgeBudgetU64,
  validateNodeBudgetU64,
  validateTopoStepU64,
  validateWorkBudgetU64,
  type AutomationSpan,
  type BranchCompensation,
  type BudgetRemaining,
  type EdgeCount,
  type LatencySamples,
  type NodeCount,
  type TopoStep,
} from "./warrant_ops.js";

export {
  EdgeId,
  EdgeSpec,
  NodeId,
  NodeRecord,
  NodeSpec,
  PdcEdgeDelay,
  PdcNodeLatency,
  PortDirection,
  PortId,
  PortKind,
  PortSpec,
  RoutingGraph,
  RoutingPlan,
  assertEdgeId,
  assertEdgeSpec,
  assertNodeId,
  assertNodeSpec,
  assertPortId,
  assertPortSpec,
  assertRoutingGraph,
  assertRoutingPlan,
} from "./graph.js";

export {
  DelayLine,
  DryWetAligner,
  DryWetAlignment,
  assertDelayLine,
  assertDryWetAligner,
  assertDryWetAlignment,
  computeDelayBufferFrames,
  computeDryWetAlignment,
} from "./pdc.js";

export {
  AutomationCurve,
  AutomationLane,
  AutomationPoint,
  assertAutomationCurve,
  assertAutomationLane,
  assertAutomationPoint,
  interpolateSegment,
  type AutomationCurveKind,
  type AutomationCurveParams,
} from "./automation.js";
