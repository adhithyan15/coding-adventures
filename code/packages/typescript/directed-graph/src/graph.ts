/**
 * graph.ts -- Directed Graph with Built-in Algorithms
 * ====================================================
 *
 * This module contains the directed graph itself: the data structure,
 * mutation methods, query methods, and graph algorithms. Everything lives in
 * one class because the algorithms need direct access to the adjacency maps.
 * It implements the Warrant contract
 * `code/specs/contracts/directed-graph/directed-graph.warrant`; section
 * numbers below ("section 4") refer to that file.
 *
 * Internal Storage
 * ----------------
 *
 * We maintain **two** adjacency maps:
 *
 * - `_forward.get(u)`  = the nodes that `u` points TO, with each edge's weight
 * - `_reverse.get(v)`  = the nodes that point TO `v`, with the same weights
 *
 * Every node has an entry in both maps, even with no edges, so
 * `this.#forward.has(node)` is the canonical "does this node exist?" check.
 *
 * Why two maps? Many algorithms walk edges in *both* directions:
 *
 * - `topologicalSort` needs each node's in-degree: `_reverse.get(n).size`.
 * - `transitiveDependents` walks backwards: a forward walk on `_reverse`.
 * - `removeNode` removes incoming and outgoing edges in O(degree).
 *
 * Every `addEdge` and `removeEdge` updates both maps, O(1) each.
 *
 * The contract's rules, in brief
 * ------------------------------
 *
 * 1. **Every operation is all-or-nothing.** Each mutator checks everything it
 *    can refuse BEFORE it changes anything, so a refused call leaves the graph
 *    exactly as it was.
 *
 * 2. **Which refusal wins** when several apply (section 5): names (from before
 *    to), then the weight, then the properties, then a self-loop, then the
 *    node, edge and property limits.
 *
 * 3. **Canonical order.** Every list this class returns is sorted by code
 *    point (UTF-8 byte order; `text.ts`), never by insertion order. Two graphs
 *    with the same contents answer every question the same way, however they
 *    were built.
 *
 * 4. **Limits** (section 4) are chosen at construction and checked before
 *    anything is stored, so a graph cannot grow past them (CWE-400, CWE-770).
 *
 * 5. **No recursion** follows the graph's shape (CWE-674): every search keeps
 *    its own stack or queue, so a chain of a million nodes is ordinary input.
 */

import {
  CycleError,
  EdgeLimitExceededError,
  EdgeNotFoundError,
  InvalidLimitError,
  InvalidNameError,
  InvalidPropertyError,
  InvalidWeightError,
  NodeLimitExceededError,
  NodeNotFoundError,
  PropertyLimitExceededError,
  SelfLoopError,
} from "./errors.js";
import { readBounded, readFields, readPropertyInput, safeMeter } from "./input.js";
import { compareText, isValidName, isWellFormed, sortedText, utf8Length } from "./text.js";

export {
  CycleError,
  EdgeNotFoundError,
  NodeNotFoundError,
} from "./errors.js";

// ---------------------------------------------------------------------------
// Limits (section 4)
// ---------------------------------------------------------------------------

/**
 * How big a graph may grow. Every field has a default and a hard maximum:
 *
 *     field               default      hard maximum
 *     maxNodes            65536        1048576
 *     maxEdges            262144       4194304   (labeled: (src, dst, label))
 *     maxNameBytes        1024         4096      (at least 1)
 *     maxLabelBytes       256          4096      (at least 1)
 *     maxProperties       64           1024      per property list
 *     maxValueBytes       4096         65536
 *     maxPropertyBytes    16777216     67108864  keys plus values, whole graph
 *
 * A caller passes only the fields it wants to change.
 */
export interface GraphLimits {
  readonly maxNodes: number;
  readonly maxEdges: number;
  readonly maxNameBytes: number;
  readonly maxLabelBytes: number;
  readonly maxProperties: number;
  readonly maxValueBytes: number;
  readonly maxPropertyBytes: number;
}

export const DEFAULT_LIMITS: GraphLimits = Object.freeze({
  maxNodes: 65536,
  maxEdges: 262144,
  maxNameBytes: 1024,
  maxLabelBytes: 256,
  maxProperties: 64,
  maxValueBytes: 4096,
  maxPropertyBytes: 16777216,
});

export const HARD_LIMITS: GraphLimits = Object.freeze({
  maxNodes: 1048576,
  maxEdges: 4194304,
  maxNameBytes: 4096,
  maxLabelBytes: 4096,
  maxProperties: 1024,
  maxValueBytes: 65536,
  maxPropertyBytes: 67108864,
});

/** Merges `given` over the defaults and checks the result. A field that is
 * not a whole number, is negative, exceeds its hard maximum, or is a zero
 * name or label limit is `InvalidLimitError`. */
export function resolveLimits(given: Partial<GraphLimits> | undefined): GraphLimits {
  const out: Record<string, number> = { ...DEFAULT_LIMITS };
  const keys = Object.keys(DEFAULT_LIMITS) as (keyof GraphLimits)[];
  // Each field is read once (input.ts); a getter that throws, a Proxy, or a
  // limits value that is not an object is InvalidLimitError.
  const fields = readFields(given, keys, () => new InvalidLimitError());
  for (const key of keys) {
    const value = fields?.[key];
    if (value === undefined) continue;
    if (typeof value !== "number" || !Number.isSafeInteger(value) || value < 0 || value > HARD_LIMITS[key]) {
      throw new InvalidLimitError();
    }
    out[key] = value;
  }
  if (out.maxNameBytes === 0 || out.maxLabelBytes === 0) throw new InvalidLimitError();
  return Object.freeze(out as unknown as GraphLimits);
}

// ---------------------------------------------------------------------------
// Properties (section 3)
// ---------------------------------------------------------------------------

/** A property value: null, a boolean, a finite number, or well-formed text
 * of at most `maxValueBytes` bytes (any characters). */
export type GraphPropertyValue = string | number | boolean | null;
/** Properties as an object, as most callers write them. */
export type GraphPropertyBag = Record<string, GraphPropertyValue>;
/** Properties as `[key, value]` pairs. Use this form for a key such as
 * `"__proto__"`, which an object literal cannot hold as data. */
export type GraphPropertyEntries = ReadonlyArray<readonly [string, GraphPropertyValue]>;
/** Either form. */
export type GraphPropertyInput = GraphPropertyBag | GraphPropertyEntries;
export type WeightedEdge = readonly [string, string, number];

/** How a property list is stored. A Map, never a plain object (CWE-1321): on
 * an object the key `"__proto__"` is a prototype setter, not a key. */
type PropertyMap = Map<string, GraphPropertyValue>;

/** The bytes a value counts toward `maxPropertyBytes`. */
function valueBytes(value: GraphPropertyValue): number {
  if (value === null) return 0;
  if (typeof value === "boolean") return 1;
  if (typeof value === "number") return 8;
  return utf8Length(value);
}

/** The pairs of `input`, in the order given. */

/** The sorted pairs of a stored property list. */
function sortedEntries(map: PropertyMap): [string, GraphPropertyValue][] {
  return sortedText(map.keys()).map((k) => [k, map.get(k) as GraphPropertyValue]);
}

/** A plain object built from pairs. `Object.fromEntries` defines each key as
 * an own property, `"__proto__"` included, so no key reaches a prototype. */
function bagOf(entries: readonly (readonly [string, GraphPropertyValue])[]): GraphPropertyBag {
  return Object.fromEntries(entries);
}

// ---------------------------------------------------------------------------
// A small binary heap, for the smallest-first topological order
// ---------------------------------------------------------------------------
//
// The contract asks for the LEXICOGRAPHICALLY SMALLEST order: repeatedly take
// the smallest node whose predecessors are all taken. A first-in-first-out
// queue would give an order that depends on how the graph was built; a heap
// gives the smallest ready node in O(log n).
//
//              a            parent of i is (i - 1) >> 1
//            /   \          children of i are 2i + 1 and 2i + 2
//           c     b         every parent <= its children
//          / \
//         e   d

class MinHeap {
  private readonly items: string[] = [];

  get size(): number {
    return this.items.length;
  }

  push(item: string): void {
    const a = this.items;
    a.push(item);
    let i = a.length - 1;
    while (i > 0) {
      const parent = (i - 1) >> 1;
      if (compareText(a[parent], a[i]) <= 0) break;
      [a[parent], a[i]] = [a[i], a[parent]];
      i = parent;
    }
  }

  pop(): string {
    const a = this.items;
    const top = a[0];
    const last = a.pop() as string;
    if (a.length > 0) {
      a[0] = last;
      let i = 0;
      for (;;) {
        const l = 2 * i + 1;
        const r = l + 1;
        let m = i;
        if (l < a.length && compareText(a[l], a[m]) < 0) m = l;
        if (r < a.length && compareText(a[r], a[m]) < 0) m = r;
        if (m === i) break;
        [a[m], a[i]] = [a[i], a[m]];
        i = m;
      }
    }
    return top;
  }
}

// ---------------------------------------------------------------------------
// The Graph class
// ---------------------------------------------------------------------------

/**
 * A step meter: called with a number of work units as an algorithm visits
 * nodes and edges. The default does nothing. Tests inject a counter to check
 * the contract's `bound .. steps` rows -- that every algorithm is
 * O((nodes + edges) log(nodes + edges)) (CWE-407) -- by counting work rather
 * than timing it, and without patching anything (CI-S16).
 */
export type StepMeter = (units: number) => void;

/** Options for `new Graph(..)`. */
export interface GraphOptions {
  /** Allow an edge from a node to itself. Default false. */
  allowSelfLoops?: boolean;
  /** Only the limits to change; the rest keep their defaults. */
  limits?: Partial<GraphLimits>;
  /** Counts algorithm work; for tests. Default: counts nothing. */
  meter?: StepMeter;
}

/**
 * A directed graph backed by forward and reverse adjacency maps.
 *
 * Edges are directed: `addEdge("A", "B")` means A points to B, so B is a
 * *successor* of A and A is a *predecessor* of B.
 *
 * Example:
 *
 *     const g = new Graph();
 *     g.addEdge("compile", "link");
 *     g.addEdge("link", "package");
 *     g.topologicalSort();   // ["compile", "link", "package"]
 */
/**
 * Every graph this module built. `Object.create(Graph.prototype)` passes
 * `instanceof Graph` but has none of a graph's state; the renderers ask
 * `isGraph` instead, so such an object is refused, not half-rendered.
 */
const GRAPHS = new WeakSet<object>();

export class Graph {
  readonly #forward: Map<string, Map<string, number>> = new Map();
  readonly #reverse: Map<string, Map<string, number>> = new Map();
  readonly #graphProperties: PropertyMap = new Map();
  readonly #nodeProperties: Map<string, PropertyMap> = new Map();

  // Edge property lists are found by two lookups, from -> to -> list. Joining
  // the two names into one string key cannot work (CWE-1289): any separator
  // could also occur inside a name. The weight is NOT kept here; it lives in
  // the adjacency maps, and `edgeProperties` adds it on the way out.
  readonly #edgeProperties: Map<string, Map<string, PropertyMap>> = new Map();

  readonly #allowSelfLoops: boolean;
  readonly #limits: GraphLimits;
  #edgeCount = 0;
  #propertyBytes = 0;
  readonly #meter: StepMeter;

  constructor(options?: GraphOptions) {
    // Options are read once each; options that cannot be read (a Proxy, a
    // getter that throws, a number) are InvalidLimitError, because the
    // limits are what they configure.
    const fields = readFields(options, ["allowSelfLoops", "limits", "meter"], () => new InvalidLimitError());
    this.#limits = resolveLimits(fields?.limits as Partial<GraphLimits> | undefined);
    this.#allowSelfLoops = fields?.allowSelfLoops === true;
    this.#meter = safeMeter(fields?.meter);
    GRAPHS.add(this);
  }

  /** Whether `addEdge(a, a)` is allowed. */
  get allowSelfLoops(): boolean {
    return this.#allowSelfLoops;
  }

  /** The limits this graph was built with. */
  get limits(): GraphLimits {
    return this.#limits;
  }

  // ------------------------------------------------------------------
  // Checks shared by the mutators
  // ------------------------------------------------------------------

  #checkName(name: unknown): asserts name is string {
    if (!isValidName(name, this.#limits.maxNameBytes)) throw new InvalidNameError();
  }

  /**
   * Checks a property list against section 3 and returns its pairs. A key is
   * a name (1..maxNameBytes, no control characters); a value is null, a
   * boolean, a finite number, or well-formed text of at most maxValueBytes.
   * A key may appear once. `forEdge` also refuses the key "weight", which
   * `addEdge` takes as its own argument.
   */
  #checkProperties(
    input: GraphPropertyInput,
    forEdge: boolean,
  ): (readonly [string, GraphPropertyValue])[] {
    // A fresh copy, read once (input.ts): what is checked below is exactly
    // what is stored, however the caller's object behaves.
    const entries = readPropertyInput(input, this.#limits.maxProperties);
    const seen = new Set<string>();
    for (const [key, value] of entries) {
      if (typeof key !== "string" || !isValidName(key, this.#limits.maxNameBytes) || seen.has(key)) {
        throw new InvalidPropertyError();
      }
      if (forEdge && key === "weight") throw new InvalidPropertyError();
      this.#checkValue(value);
      seen.add(key);
    }
    return entries as [string, GraphPropertyValue][];
  }

  #checkValue(value: unknown): asserts value is GraphPropertyValue {
    if (value === null || typeof value === "boolean") return;
    if (typeof value === "number" && Number.isFinite(value)) return;
    if (typeof value === "string" && isWellFormed(value) && utf8Length(value) <= this.#limits.maxValueBytes) return;
    throw new InvalidPropertyError();
  }

  /**
   * Checks that merging `entries` into `existing` stays within the property
   * limits, and returns the change in `_propertyBytes` it would make.
   */
  #propertyGrowth(
    existing: PropertyMap | undefined,
    entries: readonly (readonly [string, GraphPropertyValue])[],
  ): number {
    let count = existing?.size ?? 0;
    let growth = 0;
    for (const [key, value] of entries) {
      const old = existing?.get(key);
      if (existing === undefined || !existing.has(key)) {
        count += 1;
        growth += utf8Length(key) + valueBytes(value);
      } else {
        growth += valueBytes(value) - valueBytes(old as GraphPropertyValue);
      }
    }
    if (count > this.#limits.maxProperties) throw new PropertyLimitExceededError();
    if (this.#propertyBytes + growth > this.#limits.maxPropertyBytes) throw new PropertyLimitExceededError();
    return growth;
  }

  static #listBytes(map: PropertyMap | undefined): number {
    let bytes = 0;
    if (map !== undefined) for (const [k, v] of map) bytes += utf8Length(k) + valueBytes(v);
    return bytes;
  }

  // ------------------------------------------------------------------
  // Nodes
  // ------------------------------------------------------------------

  /**
   * Adds a node, or merges properties into an existing one. Adding a node
   * that is already there changes nothing else.
   *
   * Refuses: `InvalidNameError`, `InvalidPropertyError`,
   * `NodeLimitExceededError`, `PropertyLimitExceededError`.
   */
  addNode(node: string, properties: GraphPropertyInput = {}): void {
    this.#checkName(node);
    const entries = this.#checkProperties(properties, false);
    const isNew = !this.#forward.has(node);
    if (isNew && this.#forward.size + 1 > this.#limits.maxNodes) throw new NodeLimitExceededError();
    const existing = this.#nodeProperties.get(node);
    const growth = this.#propertyGrowth(existing, entries);
    // Every check passed: now change the graph.
    if (isNew) this.#insertNode(node);
    const bag = this.#nodeProperties.get(node) as PropertyMap;
    for (const [key, value] of entries) bag.set(key, value);
    this.#propertyBytes += growth;
  }

  #insertNode(node: string): void {
    this.#forward.set(node, new Map());
    this.#reverse.set(node, new Map());
    this.#nodeProperties.set(node, new Map());
    this.#edgeProperties.set(node, new Map());
  }

  /** Removes a node and every edge that touches it. `NodeNotFoundError` if
   * the node is not there. */
  removeNode(node: string): void {
    const out = this.#forward.get(node);
    if (out === undefined) throw new NodeNotFoundError();
    const into = this.#reverse.get(node) as Map<string, number>;
    // Everything that runs code of ours -- counting the bytes to free -- is
    // done before the first change. A RangeError from a nearly full call
    // stack can then only strike while the graph is still whole; the
    // changes below are built-in Map operations and plain arithmetic.
    let freed = Graph.#listBytes(this.#nodeProperties.get(node));
    let edges = 0;
    for (const successor of out.keys()) {
      freed += Graph.#listBytes(this.#edgeProperties.get(node)?.get(successor));
      edges += 1;
    }
    for (const predecessor of into.keys()) {
      if (predecessor === node) continue; // a self-loop, counted above
      freed += Graph.#listBytes(this.#edgeProperties.get(predecessor)?.get(node));
      edges += 1;
    }
    for (const successor of out.keys()) (this.#reverse.get(successor) as Map<string, number>).delete(node);
    for (const predecessor of into.keys()) {
      if (predecessor === node) continue;
      (this.#forward.get(predecessor) as Map<string, number>).delete(node);
      (this.#edgeProperties.get(predecessor) as Map<string, PropertyMap>).delete(node);
    }
    this.#edgeCount -= edges;
    this.#forward.delete(node);
    this.#reverse.delete(node);
    this.#nodeProperties.delete(node);
    this.#edgeProperties.delete(node);
    this.#propertyBytes -= freed;
  }

  /** True if the node is in the graph. Any string may be asked about. */
  hasNode(node: string): boolean {
    return this.#forward.has(node);
  }

  /** All nodes, in canonical order. */
  nodes(): string[] {
    return sortedText(this.#forward.keys());
  }

  /** The number of nodes. */
  get size(): number {
    return this.#forward.size;
  }

  /** The number of edges. */
  get edgeCount(): number {
    return this.#edgeCount;
  }

  // ------------------------------------------------------------------
  // Edges
  // ------------------------------------------------------------------

  /**
   * Adds the edge `fromNode -> toNode` with a weight (default 1), creating
   * either node if needed. Adding an edge that is already there replaces its
   * weight and merges its properties.
   *
   * Refuses, in this order: `InvalidNameError` (from, then to),
   * `InvalidWeightError` (not a finite number), `InvalidPropertyError`
   * (including a "weight" key), `SelfLoopError`, `NodeLimitExceededError`,
   * `EdgeLimitExceededError`, `PropertyLimitExceededError`.
   */
  addEdge(fromNode: string, toNode: string, weight = 1.0, properties: GraphPropertyInput = {}): void {
    this.#checkName(fromNode);
    this.#checkName(toNode);
    if (typeof weight !== "number" || !Number.isFinite(weight)) throw new InvalidWeightError();
    const entries = this.#checkProperties(properties, true);
    if (fromNode === toNode && !this.#allowSelfLoops) throw new SelfLoopError();
    let nodesAfter = this.#forward.size;
    if (!this.#forward.has(fromNode)) nodesAfter += 1;
    if (toNode !== fromNode && !this.#forward.has(toNode)) nodesAfter += 1;
    if (nodesAfter > this.#limits.maxNodes) throw new NodeLimitExceededError();
    const isNew = !Graph.prototype.hasEdge.call(this, fromNode, toNode);
    if (isNew && this.#edgeCount + 1 > this.#limits.maxEdges) throw new EdgeLimitExceededError();
    const existing = this.#edgeProperties.get(fromNode)?.get(toNode);
    const growth = this.#propertyGrowth(existing, entries);
    // Every check passed: now change the graph.
    if (!this.#forward.has(fromNode)) this.#insertNode(fromNode);
    if (!this.#forward.has(toNode)) this.#insertNode(toNode);
    (this.#forward.get(fromNode) as Map<string, number>).set(toNode, weight);
    (this.#reverse.get(toNode) as Map<string, number>).set(fromNode, weight);
    const bags = this.#edgeProperties.get(fromNode) as Map<string, PropertyMap>;
    let bag = bags.get(toNode);
    if (bag === undefined) {
      bag = new Map();
      bags.set(toNode, bag);
    }
    for (const [key, value] of entries) bag.set(key, value);
    if (isNew) this.#edgeCount += 1;
    this.#propertyBytes += growth;
  }

  /** Removes one edge; both nodes stay. `EdgeNotFoundError` if the edge is
   * not there, even when a node is missing too. */
  removeEdge(fromNode: string, toNode: string): void {
    if (!Graph.prototype.hasEdge.call(this, fromNode, toNode)) throw new EdgeNotFoundError();
    // Count first, change after (see removeNode).
    const bags = this.#edgeProperties.get(fromNode) as Map<string, PropertyMap>;
    const freed = Graph.#listBytes(bags.get(toNode));
    (this.#forward.get(fromNode) as Map<string, number>).delete(toNode);
    (this.#reverse.get(toNode) as Map<string, number>).delete(fromNode);
    bags.delete(toNode);
    this.#propertyBytes -= freed;
    this.#edgeCount -= 1;
  }

  /** True if the edge `fromNode -> toNode` is in the graph. */
  hasEdge(fromNode: string, toNode: string): boolean {
    return this.#forward.get(fromNode)?.has(toNode) ?? false;
  }

  /** All edges as `[from, to]`, in canonical order of (from, to). */
  edges(): [string, string][] {
    return Graph.prototype.edgesWeighted.call(this).map(([a, b]) => [a, b]);
  }

  /** All edges with their weights, in canonical order of (from, to). */
  edgesWeighted(): WeightedEdge[] {
    const result: WeightedEdge[] = [];
    for (const from of sortedText(this.#forward.keys())) {
      const out = this.#forward.get(from) as Map<string, number>;
      for (const to of sortedText(out.keys())) result.push([from, to, out.get(to) as number]);
    }
    return result;
  }

  /** The weight of an edge. `EdgeNotFoundError` if it is not there. */
  edgeWeight(fromNode: string, toNode: string): number {
    const weight = this.#forward.get(fromNode)?.get(toNode);
    if (weight === undefined) throw new EdgeNotFoundError();
    return weight;
  }

  // ------------------------------------------------------------------
  // Graph and node properties
  // ------------------------------------------------------------------

  /** The graph's properties as an object, keys in canonical order. */
  graphProperties(): GraphPropertyBag {
    return bagOf(Graph.prototype.graphPropertyList.call(this));
  }

  /** The graph's properties as sorted `[key, value]` pairs. */
  graphPropertyList(): [string, GraphPropertyValue][] {
    return sortedEntries(this.#graphProperties);
  }

  /** Sets one graph property. `InvalidPropertyError`,
   * `PropertyLimitExceededError`. */
  setGraphProperty(key: string, value: GraphPropertyValue): void {
    const entries = this.#checkProperties([[key, value]], false);
    const growth = this.#propertyGrowth(this.#graphProperties, entries);
    this.#graphProperties.set(key, value); // the change first, the counter last
    this.#propertyBytes += growth;
  }

  /** Removes one graph property; a missing key changes nothing. */
  removeGraphProperty(key: string): void {
    Graph.#removeFrom(this.#graphProperties, key, this);
  }

  static #removeFrom(map: PropertyMap, key: string, graph: Graph): void {
    if (!map.has(key)) return;
    // The change itself comes first and the counter last: when the JIT
    // inlines the byte count, the built-in `delete` is the first real call,
    // and it can be what throws when the call stack is nearly full.
    const freed = utf8Length(key) + valueBytes(map.get(key) as GraphPropertyValue);
    map.delete(key);
    graph.#propertyBytes -= freed;
  }

  /** A node's properties as an object. `NodeNotFoundError`. */
  nodeProperties(node: string): GraphPropertyBag {
    return bagOf(Graph.prototype.nodePropertyList.call(this, node));
  }

  /** A node's properties as sorted pairs. `NodeNotFoundError`. */
  nodePropertyList(node: string): [string, GraphPropertyValue][] {
    const map = this.#nodeProperties.get(node);
    if (map === undefined) throw new NodeNotFoundError();
    return sortedEntries(map);
  }

  /** Sets one node property. `NodeNotFoundError`, `InvalidPropertyError`,
   * `PropertyLimitExceededError`. */
  setNodeProperty(node: string, key: string, value: GraphPropertyValue): void {
    const map = this.#nodeProperties.get(node);
    if (map === undefined) throw new NodeNotFoundError();
    const entries = this.#checkProperties([[key, value]], false);
    const growth = this.#propertyGrowth(map, entries);
    map.set(key, value); // the change first, the counter last
    this.#propertyBytes += growth;
  }

  /** Removes one node property. `NodeNotFoundError`. */
  removeNodeProperty(node: string, key: string): void {
    const map = this.#nodeProperties.get(node);
    if (map === undefined) throw new NodeNotFoundError();
    Graph.#removeFrom(map, key, this);
  }

  // ------------------------------------------------------------------
  // Edge properties. The key "weight" is the edge's weight: it is always
  // listed, setting it sets the weight, and removing it resets it to 1.
  // ------------------------------------------------------------------

  /** An edge's properties as an object, "weight" included. */
  edgeProperties(fromNode: string, toNode: string): GraphPropertyBag {
    return bagOf(Graph.prototype.edgePropertyList.call(this, fromNode, toNode));
  }

  /** An edge's properties as sorted pairs, "weight" included.
   * `EdgeNotFoundError`. */
  edgePropertyList(fromNode: string, toNode: string): [string, GraphPropertyValue][] {
    const weight = Graph.prototype.edgeWeight.call(this, fromNode, toNode);
    const map = new Map(this.#edgeProperties.get(fromNode)?.get(toNode));
    map.set("weight", weight);
    return sortedEntries(map);
  }

  /** Sets one edge property. For "weight" the value must be a finite number
   * (`InvalidWeightError`). `EdgeNotFoundError`, `InvalidPropertyError`,
   * `PropertyLimitExceededError`. */
  setEdgeProperty(fromNode: string, toNode: string, key: string, value: GraphPropertyValue): void {
    if (!Graph.prototype.hasEdge.call(this, fromNode, toNode)) throw new EdgeNotFoundError();
    if (key === "weight") {
      if (typeof value !== "number" || !Number.isFinite(value)) throw new InvalidWeightError();
      this.#setWeight(fromNode, toNode, value);
      return;
    }
    const map = (this.#edgeProperties.get(fromNode) as Map<string, PropertyMap>).get(toNode) as PropertyMap;
    const entries = this.#checkProperties([[key, value]], false);
    const growth = this.#propertyGrowth(map, entries);
    map.set(key, value); // the change first, the counter last
    this.#propertyBytes += growth;
  }

  /** Removes one edge property; removing "weight" resets the weight to 1.
   * `EdgeNotFoundError`. */
  removeEdgeProperty(fromNode: string, toNode: string, key: string): void {
    if (!Graph.prototype.hasEdge.call(this, fromNode, toNode)) throw new EdgeNotFoundError();
    if (key === "weight") {
      this.#setWeight(fromNode, toNode, 1.0);
      return;
    }
    const map = (this.#edgeProperties.get(fromNode) as Map<string, PropertyMap>).get(toNode) as PropertyMap;
    Graph.#removeFrom(map, key, this);
  }

  #setWeight(fromNode: string, toNode: string, weight: number): void {
    (this.#forward.get(fromNode) as Map<string, number>).set(toNode, weight);
    (this.#reverse.get(toNode) as Map<string, number>).set(fromNode, weight);
  }

  // ------------------------------------------------------------------
  // Neighbours
  // ------------------------------------------------------------------

  /** The nodes with an edge into `node`, in canonical order.
   * `NodeNotFoundError`. */
  predecessors(node: string): string[] {
    const into = this.#reverse.get(node);
    if (into === undefined) throw new NodeNotFoundError();
    return sortedText(into.keys());
  }

  /** The nodes `node` has an edge to, in canonical order.
   * `NodeNotFoundError`. */
  successors(node: string): string[] {
    const out = this.#forward.get(node);
    if (out === undefined) throw new NodeNotFoundError();
    return sortedText(out.keys());
  }

  /** The successors with their weights, in canonical order.
   * `NodeNotFoundError`. */
  successorsWeighted(node: string): ReadonlyMap<string, number> {
    const out = this.#forward.get(node);
    if (out === undefined) throw new NodeNotFoundError();
    return new Map(sortedText(out.keys()).map((n) => [n, out.get(n) as number]));
  }

  toString(): string {
    return `Graph(nodes=${this.#forward.size}, edges=${this.#edgeCount})`;
  }

  // ------------------------------------------------------------------
  // Algorithms (section 6)
  // ------------------------------------------------------------------

  /**
   * Runs an algorithm, counting its steps in a local tally, and reports the
   * total to the step meter ONCE, after the algorithm has finished (or
   * thrown). The meter is the caller's code: called in the middle of a
   * traversal, it could change the graph under the traversal's feet -- a
   * review showed a meter that removed a node making `topologicalSort` throw
   * a TypeError, `transitiveClosure` return removed nodes, and one that kept
   * adding and removing nodes keeping a five-node closure running forever.
   * Reported afterwards, it can only count.
   */
  #metered<T>(run: (step: () => void) => T): T {
    let steps = 0;
    const step = (): void => {
      steps += 1;
    };
    try {
      return run(step);
    } finally {
      this.#meter(steps);
    }
  }

  /**
   * The lexicographically smallest topological order: repeatedly take the
   * smallest node whose predecessors are all already taken (Kahn's algorithm
   * with a heap instead of a queue).
   *
   *     a ──▶ b        ready: {a, c}  take a   ready: {b, c}  take b
   *                    ready: {c}     take c
   *     c              order: [a, b, c]
   *
   * `CycleError` if the graph has a cycle; `findCycle()` returns it.
   */
  topologicalSort(): string[] {
    return this.#metered((step) => {
      const inDegree = new Map<string, number>();
      const ready = new MinHeap();
      for (const [node, into] of this.#reverse) {
        inDegree.set(node, into.size);
        if (into.size === 0) ready.push(node);
      }
      const result: string[] = [];
      while (ready.size > 0) {
        const node = ready.pop();
        step();
        result.push(node);
        for (const successor of (this.#forward.get(node) as Map<string, number>).keys()) {
          step();
          const left = (inDegree.get(successor) as number) - 1;
          inDegree.set(successor, left);
          if (left === 0) ready.push(successor);
        }
      }
      if (result.length !== this.#forward.size) throw new CycleError();
      return result;
    });
  }

  /** True if some path leads from a node back to itself. */
  hasCycle(): boolean {
    return Graph.prototype.findCycle.call(this) !== null;
  }

  /**
   * One cycle, or null if there is none. Depth-first from the smallest
   * unvisited node, successors in canonical order; the first edge back into
   * the current path closes the cycle. The answer lists each node of the
   * cycle once and then the first one again, so a self-loop on `v` is
   * `[v, v]` and the cycle a -> b -> c -> a is `[a, b, c, a]`.
   *
   * The colours of the classic algorithm, kept with an explicit stack:
   *
   *     WHITE  not seen yet
   *     GRAY   on the current path (`position` holds its index in `path`)
   *     BLACK  finished: no cycle passes through it
   */
  findCycle(): string[] | null {
    return this.#metered((step) => {
      const position = new Map<string, number>();
      const done = new Set<string>();
      const path: string[] = [];
      const frames: { successors: string[]; next: number }[] = [];
      const enter = (node: string): void => {
        step();
        position.set(node, path.length);
        path.push(node);
        frames.push({ successors: sortedText((this.#forward.get(node) as Map<string, number>).keys()), next: 0 });
      };
      for (const start of sortedText(this.#forward.keys())) {
        if (done.has(start)) continue;
        enter(start);
        while (frames.length > 0) {
          const frame = frames[frames.length - 1];
          if (frame.next === frame.successors.length) {
            frames.pop();
            const finished = path.pop() as string;
            position.delete(finished);
            done.add(finished);
            continue;
          }
          const successor = frame.successors[frame.next++];
          step();
          const at = position.get(successor);
          if (at !== undefined) {
            const cycle = path.slice(at);
            cycle.push(successor); // close the cycle, once
            return cycle;
          }
          if (!done.has(successor)) enter(successor);
        }
      }
      return null;
    });
  }

  /** Every node reachable from `starts` along `adjacency`, starts included,
   * by one breadth-first search with its own queue. */
  #reach(
    starts: Iterable<string>,
    adjacency: Map<string, Map<string, number>>,
    step: () => void,
  ): Set<string> {
    const visited = new Set<string>(starts);
    const queue = Array.from(visited);
    for (let head = 0; head < queue.length; head++) {
      step();
      for (const next of (adjacency.get(queue[head]) as Map<string, number>).keys()) {
        step();
        if (!visited.has(next)) {
          visited.add(next);
          queue.push(next);
        }
      }
    }
    return visited;
  }

  /** Every node reachable from `node` by one or more edges, in canonical
   * order. NEVER `node` itself, even on a cycle. `NodeNotFoundError`. */
  transitiveClosure(node: string): Set<string> {
    if (!this.#forward.has(node)) throw new NodeNotFoundError();
    const reached = this.#metered((step) =>
      this.#reach((this.#forward.get(node) as Map<string, number>).keys(), this.#forward, step));
    reached.delete(node);
    return new Set(sortedText(reached));
  }

  /** Every node with a path to `node`, in canonical order. NEVER `node`
   * itself. `NodeNotFoundError`. */
  transitiveDependents(node: string): Set<string> {
    if (!this.#reverse.has(node)) throw new NodeNotFoundError();
    const reached = this.#metered((step) =>
      this.#reach((this.#reverse.get(node) as Map<string, number>).keys(), this.#reverse, step));
    reached.delete(node);
    return new Set(sortedText(reached));
  }

  /**
   * The topological order cut into levels: level 0 holds the nodes with no
   * predecessors, level k the nodes whose predecessors are all in earlier
   * levels. Nodes of one level have no edge between them, so a build can run
   * them in parallel. Each level is in canonical order. `CycleError`.
   *
   *     a ──▶ b ──▶ d        [[a], [b, c], [d]]
   *     └───▶ c ──┘
   */
  independentGroups(): string[][] {
    return this.#metered((step) => {
      const inDegree = new Map<string, number>();
      let level: string[] = [];
      for (const [node, into] of this.#reverse) {
        inDegree.set(node, into.size);
        if (into.size === 0) level.push(node);
      }
      const groups: string[][] = [];
      let placed = 0;
      while (level.length > 0) {
        level.sort(compareText);
        groups.push(level);
        placed += level.length;
        const next: string[] = [];
        for (const node of level) {
          step();
          for (const successor of (this.#forward.get(node) as Map<string, number>).keys()) {
            step();
            const left = (inDegree.get(successor) as number) - 1;
            inDegree.set(successor, left);
            if (left === 0) next.push(successor);
          }
        }
        level = next;
      }
      if (placed !== this.#forward.size) throw new CycleError();
      return groups;
    });
  }

  /**
   * A build system's question: these changed, what must be rebuilt? The
   * changed names that are in the graph plus every node with a path to them,
   * in canonical order. Unknown names are ignored (a removed package is not
   * an error). ONE search from all changed nodes together, never one per
   * node. More names than `maxNodes` is `NodeLimitExceededError`.
   */
  affectedNodes(changed: Iterable<string>): Set<string> {
    // Read one name at a time, and stop at one past the limit: an endless
    // iterable is refused, not followed (CWE-835). An iterable that throws,
    // or is not iterable, is InvalidNameError. A member that is not a string
    // names no node, so it matches nothing.
    const names = readBounded(
      changed,
      this.#limits.maxNodes,
      () => new NodeLimitExceededError(),
      () => new InvalidNameError(),
    );
    const present = names.filter((node): node is string => typeof node === "string" && this.#forward.has(node));
    return new Set(sortedText(this.#metered((step) => this.#reach(present, this.#reverse, step))));
  }
}

Object.freeze(Graph.prototype);
Object.freeze(Graph);

/** Whether `value` was built by `new Graph(..)`. */
export function isGraph(value: unknown): value is Graph {
  return typeof value === "object" && value !== null && GRAPHS.has(value);
}
