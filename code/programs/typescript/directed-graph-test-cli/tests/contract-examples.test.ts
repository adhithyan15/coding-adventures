/**
 * contract-examples.test.ts -- every example of the Warrant contract, run
 * =======================================================================
 *
 * `code/specs/contracts/directed-graph/directed-graph.warrant` holds 98
 * `example` blocks. Each is one equation:
 *
 *     example nodes_are_sorted_bytewise:
 *       nodes(Graph(false, std(), [], [Node(b"42", []), ...], [])) == [b"42", ...]
 *
 * This file READS THE CONTRACT ITSELF at test time, parses each equation with
 * the small evaluator below, runs the left side against the TypeScript
 * package, and compares. Nothing is copied by hand, so a new or changed
 * example is checked the moment it lands, and the test cannot drift from the
 * contract. (When VER37's generated test kit exists, it replaces this file.)
 *
 * The pieces:
 *
 *     .warrant text ──▶ examples() ──▶ parse() ──▶ AST
 *                                                   │
 *                     contract values ◀── evaluate()┤
 *                                                   │ an op call
 *                                                   ▼
 *                                         adapter: contract value ──▶ Graph
 *                                                  TS result ──▶ contract value
 *
 * A contract value is plain data: bytes are `{ b: "<hex>" }`, numbers are
 * `{ n: "<decimal>" }`, booleans are booleans, lists are arrays, and every
 * constructor -- a record (`Graph(..)`), a variant (`Str(..)`, `LR`), a result
 * (`Ok(..)`, `Err(..)`), an error case (`GraphError.CYCLE`) -- is
 * `{ c: "<name>", a: [<arguments>] }`. Two values are equal when their JSON
 * is equal.
 *
 * One mapping needs a word. The contract's names are UTF-8 bytes, and an
 * example may hold bytes that are not UTF-8 at all (`malformed_utf8_name`).
 * A TypeScript caller cannot hold those in a string; the nearest thing it can
 * hold is a lone surrogate, which has no UTF-8 spelling. So malformed bytes
 * reach the package as a string with a lone surrogate in it.
 */

import { readFileSync } from "node:fs";
import { describe, it, expect } from "@coding-adventures/test-bootstrap";
import {
  DirectedGraphError,
  Graph,
  LabeledDirectedGraph,
  toAsciiTable,
  toDot,
  toMermaid,
  type GraphLimits,
  type GraphPropertyValue,
} from "@coding-adventures/directed-graph/src/index.js";

// ---------------------------------------------------------------------------
// Contract values
// ---------------------------------------------------------------------------

type Value =
  | boolean
  | { b: string }
  | { n: string }
  | { c: string; a: Value[] }
  | Value[];

const ctor = (c: string, ...a: Value[]): Value => ({ c, a });
const isCtor = (v: Value, c?: string): v is { c: string; a: Value[] } =>
  typeof v === "object" && !Array.isArray(v) && "c" in v && (c === undefined || v.c === c);

const encoder = new TextEncoder();
const strictDecoder = new TextDecoder("utf-8", { fatal: true });

function hexOf(bytes: Uint8Array): string {
  return Array.from(bytes, (x) => x.toString(16).padStart(2, "0")).join("");
}
function bytesOf(hex: string): Uint8Array {
  const out = new Uint8Array(hex.length / 2);
  for (let i = 0; i < out.length; i++) out[i] = parseInt(hex.slice(2 * i, 2 * i + 2), 16);
  return out;
}
/** Contract bytes to a TypeScript string (malformed UTF-8 becomes a lone
 * surrogate, as explained at the top). */
function text(v: Value): string {
  if (typeof v !== "object" || Array.isArray(v) || !("b" in v)) throw new Error("expected bytes");
  try {
    return strictDecoder.decode(bytesOf(v.b));
  } catch {
    return "\ud800";
  }
}
const bytes = (s: string): Value => ({ b: hexOf(encoder.encode(s)) });
const nat = (v: Value): number => {
  if (typeof v !== "object" || Array.isArray(v) || !("n" in v)) throw new Error("expected a number");
  return Number(v.n);
};
const natValue = (x: number): Value => ({ n: String(x) });
const list = (v: Value): Value[] => {
  if (!Array.isArray(v)) throw new Error("expected a list");
  return v;
};

/** The 8 big-endian bytes of a binary64, and back. */
function weightOf(v: Value): number {
  const view = new DataView(bytesOf((v as { b: string }).b).buffer);
  return view.getFloat64(0, false);
}
function weightValue(x: number): Value {
  const buffer = new ArrayBuffer(8);
  new DataView(buffer).setFloat64(0, x, false);
  return { b: hexOf(new Uint8Array(buffer)) };
}

// ---------------------------------------------------------------------------
// Models (the contract's `model` lines, written in TypeScript)
// ---------------------------------------------------------------------------

const limitsValue = (xs: number[]): Value => ctor("Limits", ...xs.map(natValue));
const MODELS: Record<string, (...a: Value[]) => Value> = {
  std: () => limitsValue([65536, 262144, 1024, 256, 64, 4096, 16777216]),
  tiny: () => limitsValue([2, 1, 4, 4, 1, 4, 16]),
  one_weight: () => ({ b: "3ff0000000000000" }),
  finite: (w) => Number.isFinite(weightOf(w)),
  control_byte: (b) => nat(b) < 32 || nat(b) === 127,
  length_ok: (n, max) => nat(n) >= 1 && nat(n) <= nat(max),
  admit_limits: (l) => {
    const [nodes, edges, name, label, props, value, propBytes] = (l as { a: Value[] }).a.map(nat);
    const bad = nodes > 1048576 || edges > 4194304 || name === 0 || name > 4096 || label === 0 ||
      label > 4096 || props > 1024 || value > 65536 || propBytes > 67108864;
    return bad ? ctor("Err", ctor("GraphError.INVALID_LIMIT")) : ctor("Ok", true);
  },
  admit_edge: (namesOk, weightOk, propsOk, loopRefused, nodesAfter, edgesAfter, bytesAfter, l) => {
    const [maxNodes, maxEdges, , , , , maxBytes] = (l as { a: Value[] }).a.map(nat);
    const err = (code: string): Value => ctor("Err", ctor(`GraphError.${code}`));
    if (!namesOk) return err("INVALID_NAME");
    if (!weightOk) return err("INVALID_WEIGHT");
    if (!propsOk) return err("INVALID_PROPERTY");
    if (loopRefused) return err("SELF_LOOP");
    if (nat(nodesAfter) > maxNodes) return err("NODE_LIMIT_EXCEEDED");
    if (nat(edgesAfter) > maxEdges) return err("EDGE_LIMIT_EXCEEDED");
    if (nat(bytesAfter) > maxBytes) return err("PROPERTY_LIMIT_EXCEEDED");
    return ctor("Ok", true);
  },
};

// ---------------------------------------------------------------------------
// Probes: the same questions, asked of the PACKAGE
// ---------------------------------------------------------------------------
//
// A model is the contract's own answer, so an example that only calls a
// model would check this file against itself. Each model below therefore has
// a probe that asks the package the same question; `evaluate` runs both and
// fails the example if they disagree. (`std`, `tiny` and `one_weight` are
// constants, not questions.)

/** `Ok(true)` if `run` returns, `Err(code)` if it throws a package error. */
function resultOf(run: () => unknown): Value {
  try {
    run();
    return ctor("Ok", true);
  } catch (error) {
    return ctor("Err", ctor(`GraphError.${codeName(error)}`));
  }
}

/** Fills `holders` with properties totalling exactly `bytes`, each property
 * at most `maxName + maxValue` bytes and at most `maxProperties` per holder.
 * Returns the bytes it could not place. */
function fillBytes(bytes: number, l: GraphLimits, holders: ((k: string, v: string | null) => void)[]): number {
  let left = bytes;
  for (const put of holders) {
    for (let i = 0; i < l.maxProperties && left > 0; i++) {
      // Distinct keys: `i` in base 36, padded with "_" as long as allowed.
      const id = i.toString(36);
      const key = id + "_".repeat(Math.max(0, Math.min(left, l.maxNameBytes) - id.length));
      left -= key.length;
      const value = Math.min(left, l.maxValueBytes);
      put(key, value === 0 ? null : "v".repeat(value));
      left -= value;
    }
  }
  return left;
}

/** The bytes the graph's properties hold, counted from what it reads back. */
function storedBytes(g: Graph): number {
  const size = (v: GraphPropertyValue): number =>
    v === null ? 0 : typeof v === "boolean" ? 1 : typeof v === "number" ? 8 : Buffer.byteLength(v, "utf8");
  const listBytes = (xs: readonly (readonly [string, GraphPropertyValue])[]): number =>
    xs.reduce((sum, [k, v]) => sum + Buffer.byteLength(k, "utf8") + size(v), 0);
  return listBytes(g.graphPropertyList()) +
    g.nodes().reduce((sum, n) => sum + listBytes(g.nodePropertyList(n)), 0) +
    g.edges().reduce((sum, [a, b]) => sum + listBytes(g.edgePropertyList(a, b).filter(([k]) => k !== "weight")), 0);
}

/**
 * `admit_edge`, asked of the package: build a graph whose state realises the
 * flags and the "after" counts, then add the edge. When a count is beyond
 * what the limits let a graph hold before the call, the graph is filled to
 * the limit instead, so the call still crosses it.
 */
function probeAdmitEdge(
  namesOk: boolean, weightOk: boolean, propsOk: boolean, loopRefused: boolean,
  nodesAfter: number, edgesAfter: number, bytesAfter: number, l: GraphLimits,
): Value {
  const g = new Graph({ allowSelfLoops: !loopRefused, limits: l });
  const src = namesOk ? "a" : "";
  const dst = loopRefused ? src : "b";
  const fillers = Math.max(0, Math.min(nodesAfter - (loopRefused ? 1 : 2), l.maxNodes));
  for (let i = 0; i < fillers; i++) g.addNode(`f${i}`);
  // Filler edges: self-loops when allowed, else f_i -> f_j.
  const pairs: [string, string][] = [];
  for (let i = 0; i < fillers; i++) {
    for (let j = 0; j < fillers; j++) if (i !== j || !loopRefused) pairs.push([`f${i}`, `f${j}`]);
  }
  const edges = Math.max(0, Math.min(edgesAfter - 1, l.maxEdges));
  if (edges > pairs.length) throw new Error("admit_edge probe: these counts cannot be realised");
  for (const [a, b] of pairs.slice(0, edges)) g.addEdge(a, b);
  // Property bytes: the new edge carries what it can; the rest is stored first.
  const edgeProps: [string, GraphPropertyValue][] = [];
  const target = Math.min(bytesAfter, l.maxPropertyBytes + 1);
  const edgeShare = target > l.maxPropertyBytes ? Math.min(target, l.maxNameBytes + l.maxValueBytes) : 0;
  const unplaced = fillBytes(edgeShare, l, [(k, v) => edgeProps.push([k, v])]);
  const before = Math.min(target - (edgeShare - unplaced), l.maxPropertyBytes);
  const holders = [(k: string, v: string | null) => g.setGraphProperty(k, v)];
  for (let i = 0; i < fillers; i++) holders.push((k, v) => g.setNodeProperty(`f${i}`, k, v));
  const left = fillBytes(before, l, holders);
  fillBytes(left, l, [(k, v) => edgeProps.push([k, v])]);
  if (!propsOk) edgeProps.splice(0, edgeProps.length, ["weight", 1]);
  const result = resultOf(() => g.addEdge(src, dst, weightOk ? 1 : Number.NaN, edgeProps));
  // When the edge went in, the counts must be the ones the example names.
  if (isCtor(result, "Ok")) {
    const got = [g.nodes().length, g.edgeCount, storedBytes(g)];
    if (JSON.stringify(got) !== JSON.stringify([nodesAfter, edgesAfter, bytesAfter])) {
      throw new Error(`admit_edge probe realised ${JSON.stringify(got)}`);
    }
  }
  return result;
}

const PROBES: Record<string, (...a: Value[]) => Value> = {
  finite: (w) => !isCtor(resultOf(() => new Graph().addEdge("a", "b", weightOf(w))), "Err"),
  control_byte: (b) => isCtor(resultOf(() => new Graph().addNode(String.fromCharCode(nat(b)))), "Err"),
  length_ok: (n, max) =>
    isCtor(resultOf(() => new Graph({ limits: { maxNameBytes: nat(max) } }).addNode("x".repeat(nat(n)))), "Ok"),
  admit_limits: (l) => resultOf(() => new Graph({ limits: limitsOf(l) })),
  admit_edge: (...a) => probeAdmitEdge(
    a[0] as boolean, a[1] as boolean, a[2] as boolean, a[3] as boolean, nat(a[4]), nat(a[5]), nat(a[6]), limitsOf(a[7]),
  ),
};
const CONSTANTS = new Set(["std", "tiny", "one_weight"]);

// ---------------------------------------------------------------------------
// Adapter: contract values to the package and back
// ---------------------------------------------------------------------------

function limitsOf(v: Value): GraphLimits {
  const [maxNodes, maxEdges, maxNameBytes, maxLabelBytes, maxProperties, maxValueBytes, maxPropertyBytes] =
    (v as { a: Value[] }).a.map(nat);
  return { maxNodes, maxEdges, maxNameBytes, maxLabelBytes, maxProperties, maxValueBytes, maxPropertyBytes };
}
function limitsBack(l: GraphLimits): Value {
  return limitsValue([l.maxNodes, l.maxEdges, l.maxNameBytes, l.maxLabelBytes, l.maxProperties, l.maxValueBytes, l.maxPropertyBytes]);
}
function propertyValueOf(v: Value): GraphPropertyValue {
  if (!isCtor(v)) throw new Error("expected a property value");
  switch (v.c) {
    case "Null": return null;
    case "Flag": return v.a[0] as boolean;
    case "Number": return weightOf(v.a[0]);
    case "Str": return text(v.a[0]);
  }
  throw new Error(`unknown property value ${v.c}`);
}
function propertyValueBack(x: GraphPropertyValue): Value {
  if (x === null) return ctor("Null");
  if (typeof x === "boolean") return ctor("Flag", x);
  if (typeof x === "number") return ctor("Number", weightValue(x));
  return ctor("Str", bytes(x));
}
/** A contract property list as `[key, value]` pairs, the order kept. */
function propertiesOf(v: Value): [string, GraphPropertyValue][] {
  return list(v).map((p) => {
    const [key, value] = (p as { a: Value[] }).a;
    return [text(key), propertyValueOf(value)];
  });
}
function propertiesBack(entries: readonly (readonly [string, GraphPropertyValue])[]): Value {
  return entries.map(([k, x]) => ctor("Property", bytes(k), propertyValueBack(x)));
}

/** Builds the graph a record describes, through public operations only. */
function graphOf(v: Value): Graph {
  const [allow, limits, props, nodes, edges] = (v as { a: Value[] }).a;
  const g = new Graph({ allowSelfLoops: allow as boolean, limits: limitsOf(limits) });
  for (const [k, x] of propertiesOf(props)) g.setGraphProperty(k, x);
  for (const node of list(nodes)) {
    const [name, nodeProps] = (node as { a: Value[] }).a;
    g.addNode(text(name), propertiesOf(nodeProps));
  }
  for (const edge of list(edges)) {
    const [src, dst, weight, edgeProps] = (edge as { a: Value[] }).a;
    g.addEdge(text(src), text(dst), weightOf(weight), propertiesOf(edgeProps));
  }
  return g;
}
function graphBack(g: Graph): Value {
  return ctor(
    "Graph",
    g.allowSelfLoops,
    limitsBack(g.limits),
    propertiesBack(g.graphPropertyList()),
    g.nodes().map((n) => ctor("Node", bytes(n), propertiesBack(g.nodePropertyList(n)))),
    g.edgesWeighted().map(([a, b, w]) =>
      ctor("Edge", bytes(a), bytes(b), weightValue(w), propertiesBack(g.edgePropertyList(a, b).filter(([k]) => k !== "weight"))),
    ),
  );
}
function labeledOf(v: Value): LabeledDirectedGraph {
  const [limits, nodes, edges] = (v as { a: Value[] }).a;
  const g = new LabeledDirectedGraph({ limits: limitsOf(limits) });
  for (const n of list(nodes)) g.addNode(text(n));
  for (const e of list(edges)) {
    const [src, dst, label] = (e as { a: Value[] }).a;
    g.addEdge(text(src), text(dst), text(label));
  }
  return g;
}
function labeledBack(g: LabeledDirectedGraph): Value {
  return ctor(
    "LabeledGraph",
    limitsBack(g.limits),
    g.nodes().map(bytes),
    g.edges().map(([a, b, x]) => ctor("LEdge", bytes(a), bytes(b), bytes(x))),
  );
}
const ATTR_KEYS: Record<string, string> = {
  Shape: "shape", Color: "color", FillColor: "fillcolor", FontColor: "fontcolor",
  Style: "style", Caption: "label", PenWidth: "penwidth", Peripheries: "peripheries",
};
function optionOf(v: Value): string | undefined {
  return isCtor(v, "Some") ? text(v.a[0]) : undefined;
}
function dotOptionsOf(v: Value) {
  const [name, rankdir, nodeAttrs, initial, max] = (v as { a: Value[] }).a;
  const attrs = new Map<string, Record<string, string>>();
  for (const na of list(nodeAttrs)) {
    const [node, pairs] = (na as { a: Value[] }).a;
    const record: Record<string, string> = {};
    for (const attr of list(pairs)) {
      const [key, value] = (attr as { a: Value[] }).a;
      record[ATTR_KEYS[(key as { c: string }).c]] = text(value);
    }
    attrs.set(text(node), record);
  }
  return {
    name: text(name),
    rankdir: (rankdir as { c: string }).c as "LR" | "TB",
    nodeAttrs: attrs,
    initial: optionOf(initial),
    maxOutputBytes: nat(max),
  };
}
function mermaidOptionsOf(v: Value) {
  const [direction, initial, max] = (v as { a: Value[] }).a;
  return {
    direction: (direction as { c: string }).c === "Across" ? ("LR" as const) : ("TD" as const),
    initial: optionOf(initial),
    maxOutputBytes: nat(max),
  };
}
const sortedSet = (s: Iterable<string>): Value => [...s].map(bytes);

/** Each operation: `result` says whether it returns `Result<..>` (so a
 * thrown package error becomes `Err(code)`), and `run` calls the package. */
const OPS: Record<string, { result: boolean; run: (...a: Value[]) => Value }> = {
  new_graph: { result: true, run: (allow, l) => graphBack(new Graph({ allowSelfLoops: allow as boolean, limits: limitsOf(l) })) },
  new_labeled_graph: { result: true, run: (l) => labeledBack(new LabeledDirectedGraph({ limits: limitsOf(l) })) },
  add_node: { result: true, run: (g, n, p) => { const h = graphOf(g); h.addNode(text(n), propertiesOf(p)); return graphBack(h); } },
  remove_node: { result: true, run: (g, n) => { const h = graphOf(g); h.removeNode(text(n)); return graphBack(h); } },
  has_node: { result: false, run: (g, n) => graphOf(g).hasNode(text(n)) },
  nodes: { result: false, run: (g) => graphOf(g).nodes().map(bytes) },
  add_edge: { result: true, run: (g, a, b, w, p) => { const h = graphOf(g); h.addEdge(text(a), text(b), weightOf(w), propertiesOf(p)); return graphBack(h); } },
  remove_edge: { result: true, run: (g, a, b) => { const h = graphOf(g); h.removeEdge(text(a), text(b)); return graphBack(h); } },
  has_edge: { result: false, run: (g, a, b) => graphOf(g).hasEdge(text(a), text(b)) },
  edge_weight: { result: true, run: (g, a, b) => weightValue(graphOf(g).edgeWeight(text(a), text(b))) },
  predecessors: { result: true, run: (g, n) => graphOf(g).predecessors(text(n)).map(bytes) },
  successors: { result: true, run: (g, n) => graphOf(g).successors(text(n)).map(bytes) },
  set_graph_property: { result: true, run: (g, k, x) => { const h = graphOf(g); h.setGraphProperty(text(k), propertyValueOf(x)); return graphBack(h); } },
  set_node_property: { result: true, run: (g, n, k, x) => { const h = graphOf(g); h.setNodeProperty(text(n), text(k), propertyValueOf(x)); return graphBack(h); } },
  edge_properties: { result: true, run: (g, a, b) => propertiesBack(graphOf(g).edgePropertyList(text(a), text(b))) },
  set_edge_property: { result: true, run: (g, a, b, k, x) => { const h = graphOf(g); h.setEdgeProperty(text(a), text(b), text(k), propertyValueOf(x)); return graphBack(h); } },
  remove_edge_property: { result: true, run: (g, a, b, k) => { const h = graphOf(g); h.removeEdgeProperty(text(a), text(b), text(k)); return graphBack(h); } },
  has_cycle: { result: false, run: (g) => graphOf(g).hasCycle() },
  find_cycle: { result: false, run: (g) => { const c = graphOf(g).findCycle(); return c === null ? ctor("None") : ctor("Some", c.map(bytes)); } },
  topological_sort: { result: true, run: (g) => graphOf(g).topologicalSort().map(bytes) },
  independent_groups: { result: true, run: (g) => graphOf(g).independentGroups().map((level) => level.map(bytes)) },
  transitive_closure: { result: true, run: (g, n) => sortedSet(graphOf(g).transitiveClosure(text(n))) },
  transitive_dependents: { result: true, run: (g, n) => sortedSet(graphOf(g).transitiveDependents(text(n))) },
  affected_nodes: { result: true, run: (g, c) => sortedSet(graphOf(g).affectedNodes(new Set(list(c).map(text)))) },
  add_labeled_edge: { result: true, run: (g, a, b, x) => { const h = labeledOf(g); h.addEdge(text(a), text(b), text(x)); return labeledBack(h); } },
  remove_labeled_edge: { result: true, run: (g, a, b, x) => { const h = labeledOf(g); h.removeEdge(text(a), text(b), text(x)); return labeledBack(h); } },
  edge_labels: { result: true, run: (g, a, b) => sortedSet(labeledOf(g).labels(text(a), text(b))) },
  labeled_successors: { result: true, run: (g, n, x) => labeledOf(g).successors(text(n), text(x)).map(bytes) },
  underlying: { result: false, run: (g) => graphBack(labeledOf(g).underlying()) },
  to_dot: { result: true, run: (g, o) => bytes(toDot(graphOf(g), dotOptionsOf(o))) },
  labeled_to_dot: { result: true, run: (g, o) => bytes(toDot(labeledOf(g), dotOptionsOf(o))) },
  to_mermaid: { result: true, run: (g, o) => bytes(toMermaid(graphOf(g), mermaidOptionsOf(o))) },
  labeled_to_mermaid: { result: true, run: (g, o) => bytes(toMermaid(labeledOf(g), mermaidOptionsOf(o))) },
  to_ascii_table: { result: true, run: (g, m) => bytes(toAsciiTable(graphOf(g), { maxOutputBytes: nat(m) })) },
  labeled_to_ascii_table: { result: true, run: (g, m) => bytes(toAsciiTable(labeledOf(g), { maxOutputBytes: nat(m) })) },
};

// ---------------------------------------------------------------------------
// A tiny parser and evaluator for example expressions
// ---------------------------------------------------------------------------
//
//     expr  := term ( "==" term )?
//     term  := name ( "(" args ")" )? | name "." name | "[" args "]"
//            | b"<hex>" | <digits>[u8|u64] | true | false
//     args  := ( term ( "," term )* )?

type Ast =
  | { k: "bytes"; hex: string }
  | { k: "nat"; v: string }
  | { k: "bool"; v: boolean }
  | { k: "list"; items: Ast[] }
  | { k: "call"; name: string; args: Ast[] | null };

function parse(source: string): { left: Ast; right: Ast } {
  const tokens = source.match(/b"[0-9a-f]*"|[0-9]+(?:u8|u64)?|[A-Za-z_][A-Za-z_0-9]*|==|[()[\],.]/g) ?? [];
  if (tokens.join("").replace(/\s/g, "") !== source.replace(/\s/g, "")) {
    throw new Error(`unparsed text in: ${source}`);
  }
  let at = 0;
  const peek = (): string | undefined => tokens[at];
  const take = (want?: string): string => {
    const t = tokens[at++];
    if (t === undefined || (want !== undefined && t !== want)) throw new Error(`expected ${want ?? "a token"} in: ${source}`);
    return t;
  };
  const args = (close: string): Ast[] => {
    const out: Ast[] = [];
    if (peek() === close) { take(close); return out; }
    for (;;) {
      out.push(term());
      if (peek() === ",") { take(","); continue; }
      take(close);
      return out;
    }
  };
  const term = (): Ast => {
    const t = take();
    if (t === "[") return { k: "list", items: args("]") };
    if (t.startsWith('b"')) return { k: "bytes", hex: t.slice(2, -1) };
    if (/^[0-9]/.test(t)) return { k: "nat", v: t.replace(/u(8|64)$/, "") };
    if (t === "true" || t === "false") return { k: "bool", v: t === "true" };
    if (peek() === ".") { take("."); return { k: "call", name: `${t}.${take()}`, args: null }; }
    if (peek() === "(") { take("("); return { k: "call", name: t, args: args(")") }; }
    return { k: "call", name: t, args: null };
  };
  const left = term();
  take("==");
  const right = term();
  if (at !== tokens.length) throw new Error(`trailing text in: ${source}`);
  return { left, right };
}

function codeName(error: unknown): string {
  if (error instanceof DirectedGraphError) return error.codeName;
  throw error; // not a package error: the example fails loudly
}

function evaluate(ast: Ast): Value {
  switch (ast.k) {
    case "bytes": return { b: ast.hex };
    case "nat": return { n: ast.v };
    case "bool": return ast.v;
    case "list": return ast.items.map(evaluate);
    case "call": {
      const args = (ast.args ?? []).map(evaluate);
      const model = MODELS[ast.name];
      if (model !== undefined) {
        const expected = model(...args);
        if (CONSTANTS.has(ast.name)) return expected;
        const probe = PROBES[ast.name];
        if (probe === undefined) throw new Error(`model ${ast.name} has no probe of the package`);
        const actual = probe(...args);
        if (JSON.stringify(actual) !== JSON.stringify(expected)) {
          throw new Error(`the package answers ${ast.name} with ${JSON.stringify(actual)}, the model with ${JSON.stringify(expected)}`);
        }
        return expected;
      }
      const op = OPS[ast.name];
      if (op === undefined) return ctor(ast.name, ...args);
      // Build every input graph OUTSIDE the try below: a graph that fails to
      // build is a broken example, not the operation's `Err(code)`.
      for (const arg of args) {
        if (isCtor(arg, "Graph")) graphOf(arg);
        if (isCtor(arg, "LabeledGraph")) labeledOf(arg);
      }
      if (!op.result) return op.run(...args);
      try {
        return ctor("Ok", op.run(...args));
      } catch (error) {
        return ctor("Err", ctor(`GraphError.${codeName(error)}`));
      }
    }
  }
}

// ---------------------------------------------------------------------------
// Reading the contract
// ---------------------------------------------------------------------------

const CONTRACT = new URL("../../../../specs/contracts/directed-graph/directed-graph.warrant", import.meta.url);

/** Every `example <name>:` block and the one equation under it. */
function examples(): { name: string; body: string }[] {
  const lines = readFileSync(CONTRACT, "utf8").split("\n");
  const out: { name: string; body: string }[] = [];
  for (let i = 0; i < lines.length; i++) {
    const m = /^ {2}example ([a-z0-9_]+):$/.exec(lines[i]);
    if (m !== null) out.push({ name: m[1], body: lines[i + 1].trim() });
  }
  return out;
}

const ALL = examples();

describe("the contract's examples", () => {
  it("are all found: 98 examples, so a parsing slip cannot skip some silently", () => {
    expect(ALL.length).toBe(98);
  });

  for (const { name, body } of ALL) {
    it(name, () => {
      const { left, right } = parse(body);
      expect(JSON.stringify(evaluate(left))).toBe(JSON.stringify(evaluate(right)));
    });
  }
});

describe("the example runner itself", () => {
  it("fails an example whose two sides differ", () => {
    const { left, right } = parse('nodes(Graph(false, std(), [], [Node(b"61", [])], [])) == [b"62"]');
    expect(JSON.stringify(evaluate(left)) === JSON.stringify(evaluate(right))).toBe(false);
  });

  it("fails an example when the package and the model disagree", () => {
    // finite(+inf) is false in the model; the package agrees, so flipping the
    // model's answer must break the example.
    const real = MODELS.finite;
    let caught: unknown;
    try {
      MODELS.finite = () => true;
      evaluate(parse('finite(b"7ff0000000000000") == true').left);
    } catch (error) {
      caught = error;
    } finally {
      MODELS.finite = real;
    }
    expect(String(caught)).toContain("the package answers finite");
  });

  it("refuses a model with no probe, and an input graph that fails to build", () => {
    expect(() => evaluate(parse("length_ok(1, 4) == true").left)).not.toThrow();
    const missing = (): Value => evaluate({ k: "call", name: "no_such_model", args: [] } as Ast);
    MODELS.no_such_model = () => true;
    try {
      expect(missing).toThrow("has no probe");
    } finally {
      delete MODELS.no_such_model;
    }
    // An edge to a node with an empty name cannot be built.
    expect(() => evaluate(parse('has_node(Graph(false, std(), [], [], [Edge(b"", b"61", one_weight(), [])]), b"61") == false').left))
      .toThrow();
  });

  it("refuses text it cannot parse, instead of skipping it", () => {
    let caught: unknown;
    try {
      parse("nodes(g) == @");
    } catch (error) {
      caught = error;
    }
    expect(caught instanceof Error).toBe(true);
  });

  it("lets an error that is not the package's escape", () => {
    let caught: unknown;
    try {
      codeName(new TypeError("boom"));
    } catch (error) {
      caught = error;
    }
    expect(caught instanceof TypeError).toBe(true);
  });
});
