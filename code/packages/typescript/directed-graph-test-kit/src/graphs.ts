/**
 * graphs.ts -- a real graph behind a shattering wrapper
 * =====================================================
 *
 * The shim (VER37 section 5.8) runs a consumer's test against the REAL
 * directed graph, but lets nothing unpromised through unchanged. It does so
 * by COMPOSITION: a wrapper holds a real graph and forwards every public
 * operation to it, and on the way back out it shatters whatever the
 * contract leaves open.
 *
 *     consumer ──▶ ShimGraph.addEdge(..) ──▶ Graph.addEdge(..)      (the real one)
 *                       │                         │
 *                       │  ◀── returns ───────────┘   results: passed on unchanged
 *                       │  ◀── throws NodeNotFoundError("the node is not ..")
 *                       ▼
 *              throws a fresh NodeNotFoundError, same code, random text,
 *              extra fields, random display (dimensions.ts)
 *
 * Why not a subclass of `Graph`? Because a subclass is still a `Graph`: a
 * renderer that trusted its overridden `nodes()` could be lied to, so the
 * package's renderers call the frozen prototype methods instead and never see
 * an override (and the package is moving to refuse subclasses). A wrapper is not a
 * `Graph` at all. It holds one in a private field (`#inner`) the consumer
 * cannot reach, and the kit's own renderers (kit.ts) look the real graph up
 * again before calling the package's renderers.
 *
 * A side effect worth knowing: `kitGraph instanceof Graph` is false. The
 * contract promises operations, not a class, so a consumer that tests for
 * the class is relying on something unpromised, and the kit shows it.
 *
 * Results are NOT copied, sorted or otherwise touched. The package promises
 * fresh results in canonical order; the wrapper must not hide a broken
 * promise by repairing it.
 */

import type { Graph, LabeledDirectedGraph } from "@coding-adventures/directed-graph";
import type { Dimensions } from "./dimensions.js";

/**
 * Everything a consumer may call on a graph: the public members of `Graph`,
 * and nothing else. A mapped type over `keyof Graph` keeps only the public
 * members, so this is an interface, not the class -- a wrapper can satisfy
 * it, and a member added to `Graph` without a forwarding method here fails
 * to compile.
 */
export type GraphPort = { readonly [K in keyof Graph]: Graph[K] };

/**
 * The same for a labeled graph. `underlying()` returns a plain graph, which
 * through the kit is another wrapper.
 */
export type LabeledGraphPort =
  & { readonly [K in Exclude<keyof LabeledDirectedGraph, "underlying">]: LabeledDirectedGraph[K] }
  & { underlying(): GraphPort };

/** The real graph behind each wrapper. Only the kit can read it. */
const INNER = new WeakMap<object, Graph | LabeledDirectedGraph>();

/** The real graph behind `value`, or `value` itself if it is no wrapper. */
export function unwrap(value: unknown): unknown {
  return (typeof value === "object" && value !== null && INNER.get(value)) || value;
}

/** Calls `operation`; a refusal is thrown shattered. */
function guarded<T>(dims: Dimensions, operation: () => T): T {
  try {
    return operation();
  } catch (thrown) {
    throw dims.error(thrown);
  }
}

/**
 * A plain graph, shimmed. Every method forwards its arguments exactly as
 * given (rest parameters, so even the number of arguments is kept).
 */
class ShimGraph implements GraphPort {
  readonly #inner: Graph;
  readonly #dims: Dimensions;

  constructor(inner: Graph, dims: Dimensions) {
    this.#inner = inner;
    this.#dims = dims;
    INNER.set(this, inner);
    Object.freeze(this);
  }

  #run<T>(operation: () => T): T {
    return guarded(this.#dims, operation);
  }

  // -- shape -----------------------------------------------------------------
  get allowSelfLoops(): boolean { return this.#inner.allowSelfLoops; }
  get limits(): Graph["limits"] { return this.#inner.limits; }
  get size(): number { return this.#inner.size; }
  get edgeCount(): number { return this.#inner.edgeCount; }
  toString(): string { return this.#inner.toString(); }

  // -- nodes -----------------------------------------------------------------
  addNode(...a: Parameters<Graph["addNode"]>): void { this.#run(() => this.#inner.addNode(...a)); }
  removeNode(...a: Parameters<Graph["removeNode"]>): void { this.#run(() => this.#inner.removeNode(...a)); }
  hasNode(...a: Parameters<Graph["hasNode"]>): boolean { return this.#run(() => this.#inner.hasNode(...a)); }
  nodes(): string[] { return this.#run(() => this.#inner.nodes()); }

  // -- edges -----------------------------------------------------------------
  addEdge(...a: Parameters<Graph["addEdge"]>): void { this.#run(() => this.#inner.addEdge(...a)); }
  removeEdge(...a: Parameters<Graph["removeEdge"]>): void { this.#run(() => this.#inner.removeEdge(...a)); }
  hasEdge(...a: Parameters<Graph["hasEdge"]>): boolean { return this.#run(() => this.#inner.hasEdge(...a)); }
  edges(): ReturnType<Graph["edges"]> { return this.#run(() => this.#inner.edges()); }
  edgesWeighted(): ReturnType<Graph["edgesWeighted"]> { return this.#run(() => this.#inner.edgesWeighted()); }
  edgeWeight(...a: Parameters<Graph["edgeWeight"]>): number { return this.#run(() => this.#inner.edgeWeight(...a)); }

  // -- properties ------------------------------------------------------------
  graphProperties(): ReturnType<Graph["graphProperties"]> {
    return this.#run(() => this.#inner.graphProperties());
  }
  graphPropertyList(): ReturnType<Graph["graphPropertyList"]> {
    return this.#run(() => this.#inner.graphPropertyList());
  }
  setGraphProperty(...a: Parameters<Graph["setGraphProperty"]>): void {
    this.#run(() => this.#inner.setGraphProperty(...a));
  }
  removeGraphProperty(...a: Parameters<Graph["removeGraphProperty"]>): void {
    this.#run(() => this.#inner.removeGraphProperty(...a));
  }
  nodeProperties(...a: Parameters<Graph["nodeProperties"]>): ReturnType<Graph["nodeProperties"]> {
    return this.#run(() => this.#inner.nodeProperties(...a));
  }
  nodePropertyList(...a: Parameters<Graph["nodePropertyList"]>): ReturnType<Graph["nodePropertyList"]> {
    return this.#run(() => this.#inner.nodePropertyList(...a));
  }
  setNodeProperty(...a: Parameters<Graph["setNodeProperty"]>): void {
    this.#run(() => this.#inner.setNodeProperty(...a));
  }
  removeNodeProperty(...a: Parameters<Graph["removeNodeProperty"]>): void {
    this.#run(() => this.#inner.removeNodeProperty(...a));
  }
  edgeProperties(...a: Parameters<Graph["edgeProperties"]>): ReturnType<Graph["edgeProperties"]> {
    return this.#run(() => this.#inner.edgeProperties(...a));
  }
  edgePropertyList(...a: Parameters<Graph["edgePropertyList"]>): ReturnType<Graph["edgePropertyList"]> {
    return this.#run(() => this.#inner.edgePropertyList(...a));
  }
  setEdgeProperty(...a: Parameters<Graph["setEdgeProperty"]>): void {
    this.#run(() => this.#inner.setEdgeProperty(...a));
  }
  removeEdgeProperty(...a: Parameters<Graph["removeEdgeProperty"]>): void {
    this.#run(() => this.#inner.removeEdgeProperty(...a));
  }

  // -- neighbours --------------------------------------------------------------
  predecessors(...a: Parameters<Graph["predecessors"]>): string[] {
    return this.#run(() => this.#inner.predecessors(...a));
  }
  successors(...a: Parameters<Graph["successors"]>): string[] {
    return this.#run(() => this.#inner.successors(...a));
  }
  successorsWeighted(...a: Parameters<Graph["successorsWeighted"]>): ReturnType<Graph["successorsWeighted"]> {
    return this.#run(() => this.#inner.successorsWeighted(...a));
  }

  // -- algorithms --------------------------------------------------------------
  topologicalSort(): string[] { return this.#run(() => this.#inner.topologicalSort()); }
  hasCycle(): boolean { return this.#run(() => this.#inner.hasCycle()); }
  findCycle(): string[] | null { return this.#run(() => this.#inner.findCycle()); }
  transitiveClosure(...a: Parameters<Graph["transitiveClosure"]>): Set<string> {
    return this.#run(() => this.#inner.transitiveClosure(...a));
  }
  transitiveDependents(...a: Parameters<Graph["transitiveDependents"]>): Set<string> {
    return this.#run(() => this.#inner.transitiveDependents(...a));
  }
  independentGroups(): string[][] { return this.#run(() => this.#inner.independentGroups()); }
  affectedNodes(...a: Parameters<Graph["affectedNodes"]>): Set<string> {
    return this.#run(() => this.#inner.affectedNodes(...a));
  }
}

/** A labeled graph, shimmed the same way. */
class ShimLabeledGraph implements LabeledGraphPort {
  readonly #inner: LabeledDirectedGraph;
  readonly #dims: Dimensions;

  constructor(inner: LabeledDirectedGraph, dims: Dimensions) {
    this.#inner = inner;
    this.#dims = dims;
    INNER.set(this, inner);
    Object.freeze(this);
  }

  #run<T>(operation: () => T): T {
    return guarded(this.#dims, operation);
  }

  get limits(): LabeledDirectedGraph["limits"] { return this.#inner.limits; }
  get size(): number { return this.#inner.size; }
  get edgeCount(): number { return this.#inner.edgeCount; }

  addNode(...a: Parameters<LabeledDirectedGraph["addNode"]>): void {
    this.#run(() => this.#inner.addNode(...a));
  }
  removeNode(...a: Parameters<LabeledDirectedGraph["removeNode"]>): void {
    this.#run(() => this.#inner.removeNode(...a));
  }
  hasNode(...a: Parameters<LabeledDirectedGraph["hasNode"]>): boolean {
    return this.#run(() => this.#inner.hasNode(...a));
  }
  nodes(): string[] { return this.#run(() => this.#inner.nodes()); }
  addEdge(...a: Parameters<LabeledDirectedGraph["addEdge"]>): void {
    this.#run(() => this.#inner.addEdge(...a));
  }
  removeEdge(...a: Parameters<LabeledDirectedGraph["removeEdge"]>): void {
    this.#run(() => this.#inner.removeEdge(...a));
  }
  hasEdge(...a: Parameters<LabeledDirectedGraph["hasEdge"]>): boolean {
    return this.#run(() => this.#inner.hasEdge(...a));
  }
  edges(): [string, string, string][] { return this.#run(() => this.#inner.edges()); }
  labels(...a: Parameters<LabeledDirectedGraph["labels"]>): Set<string> {
    return this.#run(() => this.#inner.labels(...a));
  }
  successors(...a: Parameters<LabeledDirectedGraph["successors"]>): string[] {
    return this.#run(() => this.#inner.successors(...a));
  }
  predecessors(...a: Parameters<LabeledDirectedGraph["predecessors"]>): string[] {
    return this.#run(() => this.#inner.predecessors(...a));
  }
  /** The plain graph without labels -- itself shimmed. */
  underlying(): GraphPort {
    return shimGraph(this.#run(() => this.#inner.underlying()), this.#dims);
  }
  topologicalSort(): string[] { return this.#run(() => this.#inner.topologicalSort()); }
  hasCycle(): boolean { return this.#run(() => this.#inner.hasCycle()); }
  findCycle(): string[] | null { return this.#run(() => this.#inner.findCycle()); }
  transitiveClosure(...a: Parameters<LabeledDirectedGraph["transitiveClosure"]>): Set<string> {
    return this.#run(() => this.#inner.transitiveClosure(...a));
  }
  transitiveDependents(...a: Parameters<LabeledDirectedGraph["transitiveDependents"]>): Set<string> {
    return this.#run(() => this.#inner.transitiveDependents(...a));
  }
}

// CI-S16 R5: the owner freezes what it defines. Nothing outside this module
// can add or replace a method of a wrapper.
for (const cls of [ShimGraph, ShimLabeledGraph]) {
  Object.freeze(cls.prototype);
  Object.freeze(cls);
}

/** Wraps a real graph. */
export function shimGraph(inner: Graph, dims: Dimensions): GraphPort {
  return new ShimGraph(inner, dims);
}

/** Wraps a real labeled graph. */
export function shimLabeledGraph(inner: LabeledDirectedGraph, dims: Dimensions): LabeledGraphPort {
  return new ShimLabeledGraph(inner, dims);
}

/** The names of the methods and accessors each wrapper defines, for the
 * self-check that they cover every public member of the real classes. */
export const WRAPPER_PROTOTYPES = Object.freeze({
  graph: ShimGraph.prototype as object,
  labeled: ShimLabeledGraph.prototype as object,
});
