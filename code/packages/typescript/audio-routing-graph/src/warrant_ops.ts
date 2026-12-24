/**
 * §3. Exact-Domain Warrant v1 Operations (`U64`)
 *
 * Pure checked `bigint` (`0n..=0xFFFF_FFFF_FFFF_FFFFn`) validation and
 * boundary operations matching `code/specs/audio-routing-graph.warrant` (`AUD08`):
 *
 * 1. `validateNodeBudgetU64`
 * 2. `validateEdgeBudgetU64`
 * 3. `validateTopoStepU64`
 * 4. `advancePdcLatencyU64`
 * 5. `computeBranchDelayU64`
 * 6. `validateAutomationSegmentU64`
 * 7. `validateWorkBudgetU64`
 */

import {
  MAX_AUTOMATION_POINTS,
  MAX_EDGES,
  MAX_LATENCY_SAMPLES,
  MAX_NODES,
  MAX_WORK_BUDGET,
  RoutingError,
  U64_MAX,
  validateU64,
} from "./error.js";

const MAX_NODES_U64 = BigInt(MAX_NODES);
const MAX_EDGES_U64 = BigInt(MAX_EDGES);
const MAX_LATENCY_SAMPLES_U64 = BigInt(MAX_LATENCY_SAMPLES);
const MAX_AUTOMATION_POINTS_U64 = BigInt(MAX_AUTOMATION_POINTS);
const MAX_WORK_BUDGET_U64 = BigInt(MAX_WORK_BUDGET);

/** Validated total node count returned by `validateNodeBudgetU64`. */
export interface NodeCount {
  readonly nodes: bigint;
}

/** Validated total edge count returned by `validateEdgeBudgetU64`. */
export interface EdgeCount {
  readonly edges: bigint;
}

/** Result of one Kahn topological sort relaxation step returned by `validateTopoStepU64`. */
export interface TopoStep {
  readonly nextIndegree: bigint;
  readonly nextRank: bigint;
}

/** Validated cumulative latency sample count returned by `advancePdcLatencyU64`. */
export interface LatencySamples {
  readonly samples: bigint;
}

/** Per-branch PDC alignment result returned by `computeBranchDelayU64`. */
export interface BranchCompensation {
  readonly edgeArrival: bigint;
  readonly branchDelay: bigint;
}

/** Validated automation segment span returned by `validateAutomationSegmentU64`. */
export interface AutomationSpan {
  readonly segmentLen: bigint;
  readonly offset: bigint;
}

/** Remaining work units returned by `validateWorkBudgetU64`. */
export interface BudgetRemaining {
  readonly remaining: bigint;
}

/**
 * 1. Validate that adding `deltaNodes` to `currentNodes` does not overflow
 * `U64` or exceed `MAX_NODES` (`512`).
 */
export function validateNodeBudgetU64(
  currentNodes: bigint,
  deltaNodes: bigint,
): NodeCount {
  const cur = validateU64("current_nodes", currentNodes);
  const delta = validateU64("delta_nodes", deltaNodes);
  const total = cur + delta;
  if (total > U64_MAX) {
    throw RoutingError.arithmeticOverflow("node budget");
  }
  if (total > MAX_NODES_U64) {
    throw RoutingError.limitExceeded("MAX_NODES", total, MAX_NODES_U64);
  }
  return Object.freeze({ nodes: total });
}

/**
 * 2. Validate that adding `deltaEdges` to `currentEdges` does not overflow
 * `U64` or exceed `MAX_EDGES` (`4096`).
 */
export function validateEdgeBudgetU64(
  currentEdges: bigint,
  deltaEdges: bigint,
): EdgeCount {
  const cur = validateU64("current_edges", currentEdges);
  const delta = validateU64("delta_edges", deltaEdges);
  const total = cur + delta;
  if (total > U64_MAX) {
    throw RoutingError.arithmeticOverflow("edge budget");
  }
  if (total > MAX_EDGES_U64) {
    throw RoutingError.limitExceeded("MAX_EDGES", total, MAX_EDGES_U64);
  }
  return Object.freeze({ edges: total });
}

/**
 * 3. Validate one iterative Kahn topological sort relaxation step.
 */
export function validateTopoStepU64(
  remainingIndegree: bigint,
  poppedRank: bigint,
  nodeCount: bigint,
): TopoStep {
  const remIn = validateU64("remaining_indegree", remainingIndegree);
  const rank = validateU64("popped_rank", poppedRank);
  const nc = validateU64("node_count", nodeCount);

  if (nc === 0n) {
    throw RoutingError.invalidParameter(
      "node_count",
      "node_count must be >= 1",
    );
  }
  if (nc > MAX_NODES_U64) {
    throw RoutingError.limitExceeded("MAX_NODES", nc, MAX_NODES_U64);
  }
  if (remIn === 0n) {
    throw RoutingError.invalidParameter(
      "remaining_indegree",
      "cannot decrement zero indegree",
    );
  }
  if (rank >= nc) {
    throw RoutingError.outOfBounds("topological rank exceeds node_count");
  }
  return Object.freeze({
    nextIndegree: remIn - 1n,
    nextRank: rank + 1n,
  });
}

/**
 * 4. Compute `srcArrival + srcLatency` in checked `U64`, enforcing
 * `MAX_LATENCY_SAMPLES` (`1_048_576`) on both operands and their sum.
 */
export function advancePdcLatencyU64(
  srcArrival: bigint,
  srcLatency: bigint,
): LatencySamples {
  const arr = validateU64("src_arrival", srcArrival);
  const lat = validateU64("src_latency", srcLatency);

  if (arr > MAX_LATENCY_SAMPLES_U64) {
    throw RoutingError.limitExceeded(
      "MAX_LATENCY_SAMPLES",
      arr,
      MAX_LATENCY_SAMPLES_U64,
    );
  }
  if (lat > MAX_LATENCY_SAMPLES_U64) {
    throw RoutingError.limitExceeded(
      "MAX_LATENCY_SAMPLES",
      lat,
      MAX_LATENCY_SAMPLES_U64,
    );
  }
  const sum = arr + lat;
  if (sum > U64_MAX) {
    throw RoutingError.arithmeticOverflow("pdc latency sum");
  }
  if (sum > MAX_LATENCY_SAMPLES_U64) {
    throw RoutingError.limitExceeded(
      "MAX_LATENCY_SAMPLES",
      sum,
      MAX_LATENCY_SAMPLES_U64,
    );
  }
  return Object.freeze({ samples: sum });
}

/**
 * 5. Compute `edgeArrival = srcArrival + srcLatency` and
 * `branchDelay = targetArrival - edgeArrival` for automatic PDC branch alignment.
 */
export function computeBranchDelayU64(
  targetArrival: bigint,
  srcArrival: bigint,
  srcLatency: bigint,
): BranchCompensation {
  const tgt = validateU64("target_arrival", targetArrival);
  const arr = validateU64("src_arrival", srcArrival);
  const lat = validateU64("src_latency", srcLatency);

  if (tgt > MAX_LATENCY_SAMPLES_U64) {
    throw RoutingError.limitExceeded(
      "MAX_LATENCY_SAMPLES",
      tgt,
      MAX_LATENCY_SAMPLES_U64,
    );
  }
  const edgeArrival = advancePdcLatencyU64(arr, lat).samples;
  if (edgeArrival > tgt) {
    throw RoutingError.outOfBounds("edge_arrival exceeds target_arrival");
  }
  return Object.freeze({
    edgeArrival,
    branchDelay: tgt - edgeArrival,
  });
}

/**
 * 6. Validate automation point budget (`1..=MAX_AUTOMATION_POINTS`) and
 * positive sample segment `[startSample, endSample]` containing `evalSample`.
 */
export function validateAutomationSegmentU64(
  startSample: bigint,
  endSample: bigint,
  evalSample: bigint,
  pointCount: bigint,
): AutomationSpan {
  const start = validateU64("start_sample", startSample);
  const end = validateU64("end_sample", endSample);
  const ev = validateU64("eval_sample", evalSample);
  const pts = validateU64("point_count", pointCount);

  if (pts === 0n) {
    throw RoutingError.invalidParameter(
      "point_count",
      "point_count must be >= 1",
    );
  }
  if (pts > MAX_AUTOMATION_POINTS_U64) {
    throw RoutingError.limitExceeded(
      "MAX_AUTOMATION_POINTS",
      pts,
      MAX_AUTOMATION_POINTS_U64,
    );
  }
  if (start > end) {
    throw RoutingError.invalidParameter(
      "start_sample",
      "start_sample exceeds end_sample",
    );
  }
  if (start === end) {
    throw RoutingError.zeroDivision("segment_len");
  }
  if (ev < start || ev > end) {
    throw RoutingError.outOfBounds("eval_sample outside automation segment");
  }
  return Object.freeze({
    segmentLen: end - start,
    offset: ev - start,
  });
}

/**
 * 7. Validate and deduct `requested` work units from `remaining <= MAX_WORK_BUDGET`.
 */
export function validateWorkBudgetU64(
  remaining: bigint,
  requested: bigint,
): BudgetRemaining {
  const rem = validateU64("remaining", remaining);
  const req = validateU64("requested", requested);

  if (rem > MAX_WORK_BUDGET_U64) {
    throw RoutingError.limitExceeded(
      "MAX_WORK_BUDGET",
      rem,
      MAX_WORK_BUDGET_U64,
    );
  }
  if (req > rem) {
    throw RoutingError.workBudgetExhausted(req, rem);
  }
  return Object.freeze({ remaining: rem - req });
}
