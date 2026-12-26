/**
 * scenarios.ts -- random operation sequences, run on a plain graph and a kit
 * ==========================================================================
 *
 * The kit's first duty (VER37 section 5.7) is to CONFORM: under every
 * schedule, a shimmed graph must answer exactly what the real graph answers.
 * Same results, in the same order; the same refusals, with the same code,
 * code name and class; the same state afterwards. Only the unspecified
 * dimensions may differ, and those are never compared here.
 *
 * A scenario is a graph's options and a list of operations. `compareRun`
 * replays it twice -- once on `new Graph(..)`, once on `kit.graph(..)` --
 * and returns every difference it sees, as text. An empty list is a pass.
 *
 *     ops:    addEdge(a, b)   removeNode(zz)       topologicalSort()   toDot({rankdir: "XX"})
 *     plain:  ok              NODE_NOT_FOUND       [a, b]              INVALID_OPTION
 *     shim:   ok              NODE_NOT_FOUND       [a, b]              INVALID_OPTION
 *     state:  same            same                 same                same
 *
 * The names, weights and properties are drawn from small pools that include
 * refused values (an empty name, a control character, NaN, a "weight"
 * property) and look-alikes that sort differently by code unit and by code
 * point, so that refusals, precedence and order are all exercised.
 */

import {
  DirectedGraphError,
  Graph,
  LabeledDirectedGraph,
  toAsciiTable,
  toDot,
  toMermaid,
} from "@coding-adventures/directed-graph";
import { Gen } from "@coding-adventures/test-bootstrap";
import type { Kit } from "../../src/kit.js";

/** One call: a method name and its arguments (`null` for a getter). */
export interface Op {
  readonly method: string;
  readonly args: readonly unknown[] | null;
}

/** A graph to build and what to do with it. */
export interface Scenario {
  readonly kind: "graph" | "labeled";
  readonly options: unknown;
  readonly ops: readonly Op[];
}

// ---------------------------------------------------------------------------
// Pools
// ---------------------------------------------------------------------------

/** Names, two of them refused ("" and a control character), and a pair that
 * sorts one way by UTF-16 code unit and the other by code point. */
export const NAMES = ["a", "b", "c", "d", "f10", "f2", "__proto__", "\u{1F600}", "\uFB01", "", "x\u0000y"];
const LABELS = ["x", "y", "z", "", "\u0007"];
const WEIGHTS: unknown[] = [1, 2.5, -0, 0, -3, Number.NaN, Number.POSITIVE_INFINITY, "3"];
const KEYS = ["k", "m", "weight", "", "__proto__"];
const VALUES: unknown[] = [null, true, false, 1, -0, "v", "\u{1F600}", Number.NaN, {}];
const PROPERTY_INPUTS: unknown[] = [
  {},
  { k: 1 },
  { k: "v", m: null },
  [["weight", 2]],
  [["k", 1], ["k", 2]],
  [["a"]],
  { bad: {} },
  [["k", 1], ["m", 2], ["n", 3]],
  "not a bag",
];

const GRAPH_OPTIONS: unknown[] = [
  undefined,
  {},
  { allowSelfLoops: true },
  { limits: { maxNodes: 4, maxEdges: 3, maxProperties: 2 } },
  { allowSelfLoops: true, limits: { maxNameBytes: 2, maxValueBytes: 1, maxPropertyBytes: 6 } },
  { limits: { maxNodes: 2_000_000 } },
  null,
  7,
  // Frozen options: a Proxy stand-in must still describe them (kit.ts).
  Object.freeze({ allowSelfLoops: true, limits: Object.freeze({ maxNodes: 3 }) }),
  // Inherited options are not the caller's: the package ignores them.
  Object.create({ limits: { maxNodes: 1 }, allowSelfLoops: true }),
];
const LABELED_OPTIONS: unknown[] = [
  undefined,
  {},
  { limits: { maxNodes: 3, maxEdges: 4, maxLabelBytes: 1 } },
  { limits: { maxNameBytes: 0 } },
  null,
];

const DOT_OPTIONS: unknown[] = [
  undefined,
  { rankdir: "TB", name: "G\"x" },
  { rankdir: "XX" },
  { initial: "a" },
  { initial: "zz" },
  { maxOutputBytes: 12 },
  { nodeAttrs: new Map([["a", { shape: "box", color: "red" }]]) },
  { nodeAttrs: new Map([["zz", { shape: "box" }]]) },
  { maxOutputBytes: -1 },
  "options",
];
const MERMAID_OPTIONS: unknown[] = [
  undefined,
  { direction: "TD" },
  { direction: "up" },
  { initial: "b" },
  { initial: "zz" },
  { maxOutputBytes: 8 },
];
const TABLE_OPTIONS: unknown[] = [
  undefined,
  { maxOutputBytes: 10 },
  { maxOutputBytes: 1.5 },
  { meter: (): void => {} },
  { meter: 5 },
  null,
];

// ---------------------------------------------------------------------------
// Generators
// ---------------------------------------------------------------------------

const pick = <T>(pool: readonly T[]): Gen<T> => new Gen((rng) => pool[rng.bounded(pool.length)]);
const name = pick(NAMES);
const op = (method: string, ...args: Gen<unknown>[]): Gen<Op> =>
  new Gen((rng) => ({ method, args: args.map((g) => g.sample(rng)) }));
const getter = (method: string): Gen<Op> => new Gen(() => ({ method, args: null }));
const maybe = <T>(g: Gen<T>): Gen<T | undefined> => new Gen((rng) => (rng.bounded(3) === 0 ? undefined : g.sample(rng)));
const nameList = Gen.list(0, 4, name);

/** Every public operation of `Graph`, plus the three renderers. Mutators are
 * listed more than once so that graphs grow. */
const GRAPH_OPS: Gen<Op> = Gen.oneOf<Op>(
  op("addNode", name), op("addNode", name, pick(PROPERTY_INPUTS)),
  op("addEdge", name, name), op("addEdge", name, name), op("addEdge", name, name, pick(WEIGHTS)),
  op("addEdge", name, name, pick(WEIGHTS), pick(PROPERTY_INPUTS)),
  op("removeNode", name), op("hasNode", name), op("nodes"),
  getter("size"), getter("edgeCount"), getter("allowSelfLoops"), getter("limits"), op("toString"),
  op("removeEdge", name, name), op("hasEdge", name, name), op("edges"), op("edgesWeighted"),
  op("edgeWeight", name, name),
  op("graphProperties"), op("graphPropertyList"), op("setGraphProperty", pick(KEYS), pick(VALUES)),
  op("removeGraphProperty", pick(KEYS)),
  op("nodeProperties", name), op("nodePropertyList", name), op("setNodeProperty", name, pick(KEYS), pick(VALUES)),
  op("removeNodeProperty", name, pick(KEYS)),
  op("edgeProperties", name, name), op("edgePropertyList", name, name),
  op("setEdgeProperty", name, name, pick(KEYS), pick(VALUES)), op("removeEdgeProperty", name, name, pick(KEYS)),
  op("predecessors", name), op("successors", name), op("successorsWeighted", name),
  op("topologicalSort"), op("hasCycle"), op("findCycle"), op("transitiveClosure", name),
  op("transitiveDependents", name), op("independentGroups"), op("affectedNodes", nameList),
  op("render:toDot", pick(DOT_OPTIONS)), op("render:toMermaid", pick(MERMAID_OPTIONS)),
  op("render:toAsciiTable", pick(TABLE_OPTIONS)),
);

const label = pick(LABELS);

/** Every public operation of `LabeledDirectedGraph`, plus the renderers. */
const LABELED_OPS: Gen<Op> = Gen.oneOf<Op>(
  op("addNode", name), op("addEdge", name, name, label), op("addEdge", name, name, label),
  op("removeNode", name), op("hasNode", name), op("nodes"), getter("size"), getter("edgeCount"), getter("limits"),
  op("removeEdge", name, name, label), op("hasEdge", name, name), op("hasEdge", name, name, label),
  op("edges"), op("labels", name, name), op("successors", name), op("successors", name, maybe(label)),
  op("predecessors", name), op("predecessors", name, maybe(label)), op("underlying"),
  op("topologicalSort"), op("hasCycle"), op("findCycle"), op("transitiveClosure", name),
  op("transitiveDependents", name),
  op("render:toDot", pick(DOT_OPTIONS)), op("render:toMermaid", pick(MERMAID_OPTIONS)),
  op("render:toAsciiTable", pick(TABLE_OPTIONS)),
);

/** A random scenario of up to `maxOps` operations. */
export function scenarioGen(maxOps: number): Gen<Scenario> {
  return new Gen((rng) => {
    const labeled = rng.bounded(3) === 0;
    return {
      kind: labeled ? "labeled" : "graph",
      options: (labeled ? pick(LABELED_OPTIONS) : pick(GRAPH_OPTIONS)).sample(rng),
      ops: Gen.list(0, maxOps, labeled ? LABELED_OPS : GRAPH_OPS).sample(rng),
    };
  });
}

// ---------------------------------------------------------------------------
// Running and comparing
// ---------------------------------------------------------------------------

/** What one call did, in comparable form. */
type Outcome =
  | { readonly ok: string }
  | { readonly refused: DirectedGraphError }
  | { readonly crashed: unknown };

/**
 * A value as text that keeps everything the contract promises about it:
 * order, kind (Set, Map, list), the sign of zero, and a graph's whole state.
 */
export function canonical(value: unknown): string {
  const walk = (v: unknown): unknown => {
    if (typeof v === "number") return Object.is(v, -0) ? "num:-0" : `num:${v}`;
    if (v === null || typeof v !== "object") return v === undefined ? "undefined" : v;
    if (Array.isArray(v)) return v.map(walk);
    if (v instanceof Set) return { set: [...v].map(walk) };
    if (v instanceof Map) return { map: [...v].map(walk) };
    // A graph, plain or labeled, real or shimmed: compare its contents.
    if (typeof (v as { nodes?: unknown }).nodes === "function") return { graph: stateOf(v) };
    return { object: Object.entries(v).map(walk) };
  };
  return JSON.stringify(walk(value));
}

/** Everything observable about a graph's contents. */
function stateOf(graph: unknown): unknown {
  const g = graph as Graph;
  if (typeof (g as unknown as { edgesWeighted?: unknown }).edgesWeighted !== "function") {
    // A labeled graph.
    const l = graph as LabeledDirectedGraph;
    return JSON.parse(canonical({ nodes: l.nodes(), edges: l.edges(), size: l.size, count: l.edgeCount }));
  }
  const state = {
    nodes: g.nodes(),
    edges: g.edgesWeighted(),
    graphProperties: g.graphPropertyList(),
    nodeProperties: g.nodes().map((n) => g.nodePropertyList(n)),
    edgeProperties: g.edges().map(([a, b]) => g.edgePropertyList(a, b)),
    allowSelfLoops: g.allowSelfLoops,
    limits: g.limits,
  };
  return JSON.parse(canonical(state));
}

/** Runs one call and records what happened. */
function attempt(call: () => unknown): Outcome {
  try {
    return { ok: canonical(call()) };
  } catch (thrown) {
    if (thrown instanceof DirectedGraphError) return { refused: thrown };
    return { crashed: thrown };
  }
}

/** The differences between two outcomes, as text. */
function differences(where: string, plain: Outcome, shim: Outcome): string[] {
  if ("crashed" in plain || "crashed" in shim) return [`${where}: a call threw something that is no contract error`];
  if ("ok" in plain && "ok" in shim) {
    return plain.ok === shim.ok ? [] : [`${where}: results differ: ${plain.ok} vs ${shim.ok}`];
  }
  if ("refused" in plain && "refused" in shim) {
    const a = plain.refused;
    const b = shim.refused;
    const problems: string[] = [];
    if (a.code !== b.code) problems.push(`${where}: code ${a.code} became ${b.code}`);
    if (a.codeName !== b.codeName) problems.push(`${where}: codeName ${a.codeName} became ${b.codeName}`);
    if (Object.getPrototypeOf(a) !== Object.getPrototypeOf(b)) problems.push(`${where}: class ${a.name} became ${b.name}`);
    return problems;
  }
  return [`${where}: one side refused and the other did not`];
}

/** Calls `method` on a graph, or renders it. */
function invoke(
  target: unknown,
  op: Op,
  render: { toDot: typeof toDot; toMermaid: typeof toMermaid; toAsciiTable: typeof toAsciiTable },
): unknown {
  const t = target as Record<string, unknown>;
  if (op.args === null) return t[op.method];
  if (op.method.startsWith("render:")) {
    const renderer = render[op.method.slice("render:".length) as keyof typeof render] as (g: unknown, o: unknown) => string;
    return renderer(target, op.args[0]);
  }
  return (t[op.method] as (...args: unknown[]) => unknown)(...op.args);
}

/**
 * Replays `scenario` on a real graph and on `kit`'s, and lists every
 * difference in results, refusals and state.
 */
export function compareRun(kit: Kit, scenario: Scenario): string[] {
  const labeled = scenario.kind === "labeled";
  const options = scenario.options as never;
  let plain: unknown = null;
  let shim: unknown = null;
  const problems = differences(
    "construction",
    attempt(() => (plain = labeled ? new LabeledDirectedGraph(options) : new Graph(options))),
    attempt(() => (shim = labeled ? kit.labeledGraph(options) : kit.graph(options))),
  );
  if (problems.length > 0 || plain === null) return problems;
  const real = { toDot, toMermaid, toAsciiTable };
  const kitRender = { toDot: kit.toDot, toMermaid: kit.toMermaid, toAsciiTable: kit.toAsciiTable } as unknown as typeof real;
  scenario.ops.forEach((step, i) => {
    const where = `op ${i} ${step.method}`;
    problems.push(...differences(where, attempt(() => invoke(plain, step, real)), attempt(() => invoke(shim, step, kitRender))));
    if (canonical(stateOf(plain)) !== canonical(stateOf(shim))) problems.push(`${where}: state differs afterwards`);
  });
  return problems;
}
