/**
 * labeled-graph.ts -- A Directed Graph Where Edges Carry Labels
 * ==============================================================
 *
 * What is a labeled graph?
 * ------------------------
 *
 * A regular directed graph says "there IS an edge from A to B."  A labeled
 * directed graph says "there is an edge from A to B *with label L*."
 * Multiple labels can exist on the same pair of nodes, and the same label
 * can appear on different edges.
 *
 * Why do we need this?
 * --------------------
 *
 * Labeled graphs are essential for modeling systems where the *kind* of
 * relationship matters, not just its existence.  The canonical example is
 * a finite state machine (FSM):
 *
 *   - Nodes are states (e.g. "locked", "unlocked")
 *   - Edge labels are input symbols (e.g. "coin", "push")
 *   - The edge ("locked", "unlocked", "coin") means:
 *     "when in state 'locked' and input is 'coin', go to 'unlocked'"
 *
 * Self-loops are allowed because an FSM state can transition back to
 * itself (e.g. inserting a coin in an already-unlocked turnstile).
 *
 * Design: composition over inheritance
 * -------------------------------------
 *
 * Rather than inheriting from Graph, we *wrap* a Graph instance.  This
 * is the "composition" pattern — LabeledDirectedGraph HAS-A Graph rather
 * than IS-A Graph.  We do this because:
 *
 *   1. We need to set `allowSelfLoops: true` on the inner graph.
 *   2. The edge semantics are different — we store (from, to, label)
 *      triples, not just (from, to) pairs.
 *   3. We can still delegate algorithms like topologicalSort directly
 *      to the inner graph, since those only care about node connectivity.
 *
 * Internal storage
 * ----------------
 *
 * The labels are stored in a Map of Maps:
 *
 *   labels.get(fromNode).get(toNode)  ->  Set of labels on that edge
 *
 * Two lookups rather than one joined string key: a separator, NUL included,
 * can occur inside a node name, and then two different edges would share one
 * key and each other's labels (CWE-1289).
 *
 * The inner Graph handles node storage and adjacency.  The labels Map
 * adds the extra dimension of *which* labels exist on each edge.
 *
 * Contract rules (directed-graph.warrant)
 * ---------------------------------------
 *
 * - A label follows the same rules as a name, with its own size limit
 *   (`maxLabelBytes`, default 256): `InvalidLabelError` otherwise.
 * - `maxEdges` counts (from, to, label) TRIPLES here, not pairs.
 * - `addEdge` refuses names, then the label, then the node limit, then the
 *   edge limit, and changes nothing when it refuses.
 * - Removing a missing edge is `EdgeNotFoundError`, even when a node is
 *   missing too.
 * - Every list is in canonical (code point) order.
 */

import {
  EdgeLimitExceededError,
  InvalidLabelError,
  InvalidLimitError,
  InvalidNameError,
  NodeLimitExceededError,
} from "./errors.js";
import { readFields } from "./input.js";
import {
  Graph,
  CycleError,
  NodeNotFoundError,
  EdgeNotFoundError,
  resolveLimits,
  type GraphLimits,
  type StepMeter,
} from "./graph.js";
import { isValidName, sortedText } from "./text.js";

// Re-export errors so consumers can import from labeled-graph directly.
export { CycleError, NodeNotFoundError, EdgeNotFoundError };

/** Options for `new LabeledDirectedGraph(..)`. */
export interface LabeledGraphOptions {
  /** Only the limits to change; the rest keep their defaults. */
  limits?: Partial<GraphLimits>;
  /** Counts algorithm work; for tests. Default: counts nothing. */
  meter?: StepMeter;
}

/**
 * A directed graph where every edge carries one or more string labels.
 *
 * Think of it as a multi-labeled multigraph: the same (from, to) pair
 * can have multiple labels, and self-loops are allowed.
 *
 * Example (turnstile FSM):
 *
 *     const fsm = new LabeledDirectedGraph();
 *     fsm.addEdge("locked", "unlocked", "coin");
 *     fsm.addEdge("locked", "locked", "push");
 *     fsm.addEdge("unlocked", "locked", "push");
 *     fsm.addEdge("unlocked", "unlocked", "coin");
 *
 *     fsm.successors("locked", "coin");  // ["unlocked"]
 *     fsm.labels("locked", "unlocked");  // Set { "coin" }
 */
/** Every labeled graph this module built (see `isGraph` in graph.ts). */
const LABELED_GRAPHS = new WeakSet<object>();

/** Whether `value` was built by `new LabeledDirectedGraph(..)`. */
export function isLabeledGraph(value: unknown): value is LabeledDirectedGraph {
  return typeof value === "object" && value !== null && LABELED_GRAPHS.has(value);
}

export class LabeledDirectedGraph {
  /** The underlying graph that stores structural edges and nodes. Its edge
   * limit is the same number: there are never more pairs than triples. */
  readonly #graph: Graph;
  readonly #limits: GraphLimits;

  /** labels.get(from).get(to) -> the labels on that pair. */
  readonly #labels: Map<string, Map<string, Set<string>>> = new Map();
  #tripleCount = 0;

  constructor(options?: LabeledGraphOptions) {
    // Read once each (input.ts); unreadable options are InvalidLimitError.
    const fields = readFields(options, ["limits", "meter"], () => new InvalidLimitError());
    this.#limits = resolveLimits(fields?.limits as Partial<GraphLimits> | undefined);
    this.#graph = new Graph({ allowSelfLoops: true, limits: this.#limits, meter: fields?.meter as StepMeter | undefined });
    LABELED_GRAPHS.add(this);
  }

  /** The limits this graph was built with. */
  get limits(): GraphLimits {
    return this.#limits;
  }

  // ------------------------------------------------------------------
  // Nodes
  // ------------------------------------------------------------------

  /** Adds a node; adding one already there changes nothing.
   * `InvalidNameError`, `NodeLimitExceededError`. */
  addNode(node: string): void {
    this.#graph.addNode(node);
  }

  /** Removes a node and every labeled edge touching it.
   * `NodeNotFoundError`. */
  removeNode(node: string): void {
    if (!this.#graph.hasNode(node)) throw new NodeNotFoundError();
    // The label maps change first and the inner graph last, inside `try`.
    // If the inner call throws -- a RangeError when the call stack is nearly
    // full is the only way it can -- the label maps are put back, at the
    // same stack depth at which they were just changed, so the two never
    // disagree. (A red team found them disagreeing for good.)
    const outgoing = this.#labels.get(node);
    const incoming: [Map<string, Set<string>>, Set<string>][] = [];
    let removed = 0;
    for (const labels of outgoing?.values() ?? []) removed += labels.size;
    for (const pred of this.#graph.predecessors(node)) {
      if (pred === node) continue; // a self-loop is counted in `outgoing`
      const targets = this.#labels.get(pred);
      const labels = targets?.get(node);
      if (targets !== undefined && labels !== undefined) {
        incoming.push([targets, labels]);
        removed += labels.size;
      }
    }
    this.#labels.delete(node);
    for (const [targets] of incoming) targets.delete(node);
    this.#tripleCount -= removed;
    try {
      this.#graph.removeNode(node);
    } catch (error) {
      this.#tripleCount += removed;
      for (const [targets, labels] of incoming) targets.set(node, labels);
      if (outgoing !== undefined) this.#labels.set(node, outgoing);
      throw error;
    }
  }

  hasNode(node: string): boolean {
    return this.#graph.hasNode(node);
  }

  /** All nodes, in canonical order. */
  nodes(): string[] {
    return this.#graph.nodes();
  }

  get size(): number {
    return this.#graph.size;
  }

  // ------------------------------------------------------------------
  // Labeled edges
  // ------------------------------------------------------------------

  /**
   * Adds the edge `fromNode -> toNode` with `label`, creating either node if
   * needed. Adding a triple already there changes nothing.
   *
   * Refuses, in this order: `InvalidNameError` (from, then to),
   * `InvalidLabelError`, `NodeLimitExceededError`, `EdgeLimitExceededError`.
   */
  addEdge(fromNode: string, toNode: string, label: string): void {
    if (!isValidName(fromNode, this.#limits.maxNameBytes)) throw new InvalidNameError();
    if (!isValidName(toNode, this.#limits.maxNameBytes)) throw new InvalidNameError();
    if (!isValidName(label, this.#limits.maxLabelBytes)) throw new InvalidLabelError();
    let nodesAfter = this.#graph.size;
    if (!this.#graph.hasNode(fromNode)) nodesAfter += 1;
    if (toNode !== fromNode && !this.#graph.hasNode(toNode)) nodesAfter += 1;
    if (nodesAfter > this.#limits.maxNodes) throw new NodeLimitExceededError();
    if (LabeledDirectedGraph.prototype.hasEdge.call(this, fromNode, toNode, label)) return;
    if (this.#tripleCount + 1 > this.#limits.maxEdges) throw new EdgeLimitExceededError();
    // Every check passed: now change the graph.
    if (!this.#graph.hasEdge(fromNode, toNode)) this.#graph.addEdge(fromNode, toNode);
    let targets = this.#labels.get(fromNode);
    if (targets === undefined) {
      targets = new Map();
      this.#labels.set(fromNode, targets);
    }
    let labelSet = targets.get(toNode);
    if (labelSet === undefined) {
      labelSet = new Set();
      targets.set(toNode, labelSet);
    }
    labelSet.add(label);
    this.#tripleCount += 1;
  }

  /** Removes one label from an edge, and the edge itself with its last
   * label. `EdgeNotFoundError` if the triple is not there. */
  removeEdge(fromNode: string, toNode: string, label: string): void {
    const labelSet = this.#labelSet(fromNode, toNode);
    if (labelSet === undefined || !labelSet.has(label)) throw new EdgeNotFoundError();
    labelSet.delete(label);
    this.#tripleCount -= 1;
    if (labelSet.size === 0) {
      // The inner graph last, with the labels put back if it throws (see
      // removeNode).
      const targets = this.#labels.get(fromNode) as Map<string, Set<string>>;
      targets.delete(toNode);
      try {
        this.#graph.removeEdge(fromNode, toNode);
      } catch (error) {
        targets.set(toNode, labelSet);
        labelSet.add(label);
        this.#tripleCount += 1;
        throw error;
      }
    }
  }

  /** With a label, true if that triple is there; without one, true if the
   * pair has any label. */
  hasEdge(fromNode: string, toNode: string, label?: string): boolean {
    if (label === undefined) return this.#graph.hasEdge(fromNode, toNode);
    return this.#labelSet(fromNode, toNode)?.has(label) ?? false;
  }

  /** The number of (from, to, label) triples. */
  get edgeCount(): number {
    return this.#tripleCount;
  }

  /** All triples, in canonical order of (from, to, label). */
  edges(): [string, string, string][] {
    const result: [string, string, string][] = [];
    for (const from of sortedText(this.#labels.keys())) {
      const targets = this.#labels.get(from) as Map<string, Set<string>>;
      for (const to of sortedText(targets.keys())) {
        for (const label of sortedText(targets.get(to) as Set<string>)) result.push([from, to, label]);
      }
    }
    return result;
  }

  /** The labels on one pair, in canonical order; empty when the pair has no
   * edge. `NodeNotFoundError` if either node is missing. */
  labels(fromNode: string, toNode: string): Set<string> {
    if (!this.#graph.hasNode(fromNode) || !this.#graph.hasNode(toNode)) throw new NodeNotFoundError();
    return new Set(sortedText(this.#labelSet(fromNode, toNode) ?? []));
  }

  /** The successors of `node`, only along `label` when given, in canonical
   * order. `NodeNotFoundError`. */
  successors(node: string, label?: string): string[] {
    const all = this.#graph.successors(node);
    if (label === undefined) return all;
    // Every structural edge has at least one label, so its set exists.
    return all.filter((succ) => (this.#labelSet(node, succ) as Set<string>).has(label));
  }

  /** The predecessors of `node`, only along `label` when given, in canonical
   * order. `NodeNotFoundError`. */
  predecessors(node: string, label?: string): string[] {
    const all = this.#graph.predecessors(node);
    if (label === undefined) return all;
    return all.filter((pred) => (this.#labelSet(pred, node) as Set<string>).has(label));
  }

  #labelSet(fromNode: string, toNode: string): Set<string> | undefined {
    return this.#labels.get(fromNode)?.get(toNode);
  }

  // ------------------------------------------------------------------
  // The graph without its labels
  // ------------------------------------------------------------------

  /** A new plain graph with the same nodes and one weight-1 edge per
   * labeled pair, self-loops allowed. Changing it does not change this one. */
  underlying(): Graph {
    const g = new Graph({ allowSelfLoops: true, limits: this.#limits });
    for (const node of this.#graph.nodes()) g.addNode(node);
    for (const [from, to] of this.#graph.edges()) g.addEdge(from, to);
    return g;
  }

  /** The smallest topological order of the nodes. `CycleError`. */
  topologicalSort(): string[] {
    return this.#graph.topologicalSort();
  }

  hasCycle(): boolean {
    return this.#graph.hasCycle();
  }

  /** One cycle as `[v0, .., v0]`, or null. */
  findCycle(): string[] | null {
    return this.#graph.findCycle();
  }

  /** Every node reachable from `node`, never `node` itself.
   * `NodeNotFoundError`. */
  transitiveClosure(node: string): Set<string> {
    return this.#graph.transitiveClosure(node);
  }

  /** Every node with a path to `node`, never `node` itself.
   * `NodeNotFoundError`. */
  transitiveDependents(node: string): Set<string> {
    return this.#graph.transitiveDependents(node);
  }
}

Object.freeze(LabeledDirectedGraph.prototype);
Object.freeze(LabeledDirectedGraph);
