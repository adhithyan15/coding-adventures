/**
 * @module matrix
 *
 * §1. Acyclic Modulation Routing Matrix (`DAW01`).
 *
 * Enforces `MAX_MOD_NODES = 128`, `MAX_MOD_ROUTES = 128`, finite depth
 * validation & clamping to `[-1.0, 1.0]`, polarity clamping, disjoint
 * `Float64Array` evaluation buffers, and iterative Kahn topological sorting
 * that rejects any self-loop or multi-node feedback cycle fail-closed
 * (**CWE-400 / CWE-674 / CWE-835**).
 *
 * §2. Transactional Atomicity & Kahn Invariant.
 *
 * `addRoute` runs Kahn's algorithm on a candidate copy of the route graph
 * using a preallocated `Int32Array` ring/cursor queue (`O(V + E)` time, zero
 * recursion, zero dynamic string-keyed objects). If fewer than `nodeCount`
 * vertices achieve zero in-degree, a directed cycle exists and `CycleDetectedError`
 * is thrown without mutating `routes`, `topoOrder`, or `outgoing`.
 */

import {
  CycleDetectedError,
  flushDenormalUnchecked,
  LimitExceededError,
  MAX_MOD_NODES,
  MAX_MOD_ROUTES,
  NonFiniteOutputError,
  OutOfRangeError,
  readOwnProperty,
  safeFormatValue,
  validateConfigObject,
  validateDisjointFloat64Buffers,
  validateFinite,
  validateSafeInt,
} from "./error.js";

/** A directed modulation route from `source` node to `target` node. */
export interface ModRoute {
  readonly source: number;
  readonly target: number;
  /** Modulation depth, validated finite and clamped to `[-1.0, 1.0]`. */
  readonly depth: number;
  /** When `true`, source contributes over `[-1.0, 1.0]`; when `false`, over `[0.0, 1.0]`. */
  readonly bipolar: boolean;
}

/**
 * Iterative Kahn's algorithm returning `{ order, outgoing }`, or `null`
 * if a directed cycle exists (**CWE-674 / CWE-835**).
 */
function kahnToposort(
  nodeCount: number,
  routes: readonly ModRoute[],
): { readonly order: number[]; readonly outgoing: number[][] } | null {
  const inDegree = new Int32Array(nodeCount);
  const outgoing: number[][] = [];
  for (let i = 0; i < nodeCount; i++) {
    outgoing.push([]);
  }

  for (let idx = 0; idx < routes.length; idx++) {
    const r = routes[idx];
    outgoing[r.source].push(idx);
    inDegree[r.target] += 1;
  }

  const queue = new Int32Array(nodeCount);
  let head = 0;
  let tail = 0;
  for (let node = 0; node < nodeCount; node++) {
    if (inDegree[node] === 0) {
      queue[tail] = node;
      tail += 1;
    }
  }

  const order: number[] = [];
  while (head < tail) {
    const u = queue[head];
    head += 1;
    order.push(u);

    const edges = outgoing[u];
    for (let i = 0; i < edges.length; i++) {
      const routeIdx = edges[i];
      const v = routes[routeIdx].target;
      inDegree[v] -= 1;
      if (inDegree[v] === 0) {
        queue[tail] = v;
        tail += 1;
      }
    }
  }

  if (order.length !== nodeCount) {
    return null;
  }
  return { order, outgoing };
}

/**
 * Directed acyclic modulation matrix evaluated iteratively in topological order.
 */
export class ModulationMatrix {
  #nodeCount: number;
  #routes: ModRoute[] = [];
  #topoOrder: number[];
  #outgoing: number[][];

  /**
   * Construct an empty modulation matrix with `nodeCount` slots (`1..=MAX_MOD_NODES`).
   */
  constructor(nodeCount: number) {
    const n = validateSafeInt("node_count", nodeCount);
    if (n <= 0) {
      throw new OutOfRangeError("node_count", "node_count must be >= 1");
    }
    if (n > MAX_MOD_NODES) {
      throw new LimitExceededError("MAX_MOD_NODES", n, MAX_MOD_NODES);
    }

    const topoOrder: number[] = [];
    const outgoing: number[][] = [];
    for (let i = 0; i < n; i++) {
      topoOrder.push(i);
      outgoing.push([]);
    }
    this.#nodeCount = n;
    this.#topoOrder = topoOrder;
    this.#outgoing = outgoing;
  }

  /** Number of modulation nodes in this matrix. */
  nodeCount(): number {
    return this.#nodeCount;
  }

  /** Currently registered modulation routes (defensive immutable snapshot). */
  routes(): readonly ModRoute[] {
    return Object.freeze(this.#routes.slice());
  }

  /** Cached topological evaluation order (defensive immutable snapshot). */
  topologicalOrder(): readonly number[] {
    return Object.freeze(this.#topoOrder.slice());
  }

  /** Remove all routes and reset topological order to `0..nodeCount - 1`. */
  clear(): void {
    this.#routes = [];
    for (let i = 0; i < this.#nodeCount; i++) {
      this.#outgoing[i] = [];
      this.#topoOrder[i] = i;
    }
  }

  /**
   * Add a modulation route after verifying bounds, finiteness, and acyclicity.
   *
   * Runs iterative Kahn's topological sort over the candidate graph before
   * committing; if a cycle is detected, state is left unchanged and
   * `CycleDetectedError` is thrown.
   */
  addRoute(route: ModRoute): void {
    if (this.#routes.length >= MAX_MOD_ROUTES) {
      throw new LimitExceededError(
        "MAX_MOD_ROUTES",
        this.#routes.length + 1,
        MAX_MOD_ROUTES,
      );
    }

    const routeObj = validateConfigObject("route", route);
    const src = validateSafeInt("source", readOwnProperty(routeObj, "source", undefined));
    const dst = validateSafeInt("target", readOwnProperty(routeObj, "target", undefined));
    if (src < 0 || src >= this.#nodeCount) {
      throw new OutOfRangeError("source", `node ${src} >= node_count ${this.#nodeCount}`);
    }
    if (dst < 0 || dst >= this.#nodeCount) {
      throw new OutOfRangeError("target", `node ${dst} >= node_count ${this.#nodeCount}`);
    }

    const depth = validateFinite("depth", readOwnProperty(routeObj, "depth", undefined));
    const clampedRaw = depth < -1.0 ? -1.0 : depth > 1.0 ? 1.0 : depth;
    const clampedDepth = flushDenormalUnchecked(clampedRaw);

    const rawBipolar = readOwnProperty(routeObj, "bipolar", undefined);
    if (typeof rawBipolar !== "boolean") {
      throw new OutOfRangeError("bipolar", `expected boolean, got ${safeFormatValue(rawBipolar)}`);
    }

    if (src === dst) {
      throw new CycleDetectedError(src, dst);
    }

    const cleanRoute: ModRoute = Object.freeze({
      source: src,
      target: dst,
      depth: clampedDepth,
      bipolar: rawBipolar,
    });

    const candidateRoutes = this.#routes.slice();
    candidateRoutes.push(cleanRoute);

    const topo = kahnToposort(this.#nodeCount, candidateRoutes);
    if (topo === null) {
      throw new CycleDetectedError(src, dst);
    }

    this.#routes = candidateRoutes;
    this.#topoOrder = topo.order;
    this.#outgoing = topo.outgoing;
  }

  /**
   * Evaluate the acyclic modulation graph iteratively in topological order.
   *
   * - Validates `baseValues` and `outValues` are disjoint `Float64Array` buffers
   *   of exact length `nodeCount` (rejecting aliasing).
   * - Validates every element of `baseValues` is finite before writing to `outValues`.
   * - Propagates `depth`-weighted contributions along topological order, clamping
   *   unipolar sources to `[0.0, 1.0]` and bipolar values to `[-1.0, 1.0]`.
   * - Flushes subnormals and `-0.0` to `+0.0`.
   */
  evaluate(baseValues: Float64Array, outValues: Float64Array): void {
    const [srcBuf, dstBuf] = validateDisjointFloat64Buffers(
      baseValues,
      outValues,
      this.#nodeCount,
    );

    const workArray = new Float64Array(this.#nodeCount);
    for (let i = 0; i < this.#nodeCount; i++) {
      const val = validateFinite("base_values", srcBuf[i]);
      const clamped = val < -1.0 ? -1.0 : val > 1.0 ? 1.0 : val;
      workArray[i] = flushDenormalUnchecked(clamped);
    }

    for (let k = 0; k < this.#topoOrder.length; k++) {
      const srcIdx = this.#topoOrder[k];
      const rawNode = workArray[srcIdx];
      const clampedNode = flushDenormalUnchecked(
        rawNode < -1.0 ? -1.0 : rawNode > 1.0 ? 1.0 : rawNode,
      );
      workArray[srcIdx] = clampedNode;

      const edges = this.#outgoing[srcIdx];
      for (let e = 0; e < edges.length; e++) {
        const route = this.#routes[edges[e]];
        const effSrc = route.bipolar
          ? clampedNode
          : clampedNode < 0.0
            ? 0.0
            : clampedNode > 1.0
              ? 1.0
              : clampedNode;
        const dstIdx = route.target;
        const updated = workArray[dstIdx] + effSrc * route.depth;
        if (!Number.isFinite(updated)) {
          throw new NonFiniteOutputError();
        }
        const clampedDst = updated < -1.0 ? -1.0 : updated > 1.0 ? 1.0 : updated;
        workArray[dstIdx] = flushDenormalUnchecked(clampedDst);
      }
    }

    dstBuf.set(workArray);
  }
}
