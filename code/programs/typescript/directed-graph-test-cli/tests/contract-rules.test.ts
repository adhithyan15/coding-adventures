/**
 * contract-rules.test.ts -- the rules the contract added, one by one
 * ==================================================================
 *
 * The contract's examples (contract-examples.test.ts) pin one case of each
 * rule. This file walks every branch of the rules the package gained when it
 * was brought onto the contract (README rows S1 to S15): limits, names and
 * labels, property checks and accounting, error codes, and the promise that a
 * refused call changes nothing.
 *
 * "Changes nothing" is checked with `snapshot`, which reads every observable
 * part of a graph. A test calls the operation, expects the refusal, and
 * compares the snapshot from before with the one from after.
 */

import { describe, it, expect } from "@coding-adventures/test-bootstrap";
import {
  DEFAULT_LIMITS,
  DirectedGraphError,
  EdgeLimitExceededError,
  EdgeNotFoundError,
  Graph,
  GraphErrorCode,
  HARD_LIMITS,
  InvalidLabelError,
  InvalidLimitError,
  InvalidNameError,
  InvalidOptionError,
  InvalidPropertyError,
  InvalidWeightError,
  LabeledDirectedGraph,
  NodeLimitExceededError,
  NodeNotFoundError,
  PropertyLimitExceededError,
  SelfLoopError,
  compareText,
  isValidName,
  toDot,
  utf8Length,
  type GraphPropertyValue,
} from "@coding-adventures/directed-graph/src/index.js";

/** Everything a caller can observe about a plain graph. */
function snapshot(g: Graph): string {
  return JSON.stringify({
    nodes: g.nodes().map((n) => [n, g.nodePropertyList(n)]),
    edges: g.edgesWeighted().map(([a, b, w]) => [a, b, w, g.edgePropertyList(a, b)]),
    graph: g.graphPropertyList(),
    count: g.edgeCount,
  });
}

/** Runs `op`, expects it to throw `ctor`, and expects `g` unchanged. */
function refusedUnchanged(g: Graph, op: () => void, ctor: new () => Error): void {
  const before = snapshot(g);
  expect(op).toThrow(ctor);
  expect(snapshot(g)).toBe(before);
}

describe("limits (S1)", () => {
  it("default and hard limits are the contract's table", () => {
    expect(new Graph().limits).toEqual(DEFAULT_LIMITS);
    expect(HARD_LIMITS.maxNodes).toBe(1048576);
    expect(HARD_LIMITS.maxEdges).toBe(4194304);
  });

  it("refuses a limit above its hard maximum, negative, fractional, or not a number", () => {
    for (const bad of [{ maxNodes: 1048577 }, { maxEdges: -1 }, { maxProperties: 1.5 }, { maxValueBytes: Number.NaN }]) {
      expect(() => new Graph({ limits: bad })).toThrow(InvalidLimitError);
      expect(() => new LabeledDirectedGraph({ limits: bad })).toThrow(InvalidLimitError);
    }
  });

  it("refuses a zero name or label limit, and allows a zero node limit", () => {
    expect(() => new Graph({ limits: { maxNameBytes: 0 } })).toThrow(InvalidLimitError);
    expect(() => new Graph({ limits: { maxLabelBytes: 0 } })).toThrow(InvalidLimitError);
    const empty = new Graph({ limits: { maxNodes: 0 } });
    refusedUnchanged(empty, () => empty.addNode("a"), NodeLimitExceededError);
  });

  it("counts the nodes an edge would add against the node limit", () => {
    const g = new Graph({ limits: { maxNodes: 2 } });
    g.addNode("a");
    refusedUnchanged(g, () => g.addEdge("b", "c"), NodeLimitExceededError);
    g.addEdge("a", "b"); // one new node: allowed
    expect(g.size).toBe(2);
  });

  it("counts edges; replacing an edge's weight is not a new edge", () => {
    const g = new Graph({ limits: { maxEdges: 1 } });
    g.addEdge("a", "b", 1);
    g.addEdge("a", "b", 2);
    expect(g.edgeCount).toBe(1);
    refusedUnchanged(g, () => g.addEdge("b", "a"), EdgeLimitExceededError);
  });

  it("refuses more changed names than the node limit in affectedNodes", () => {
    const g = new Graph({ limits: { maxNodes: 2 } });
    expect(() => g.affectedNodes(["a", "b", "c"])).toThrow(NodeLimitExceededError);
    expect([...g.affectedNodes(["a", "b"])]).toEqual([]);
  });
});

describe("names and labels (S2)", () => {
  const BAD = ["", "a\u0000", "a\nb", "\u007f", "a\u0085", "a\u2028", "a\u2029", "\ud800", "x\udc00y"];

  it("refuses every forbidden name, at either end of an edge", () => {
    for (const bad of BAD) {
      const g = new Graph();
      g.addNode("ok");
      refusedUnchanged(g, () => g.addNode(bad), InvalidNameError);
      refusedUnchanged(g, () => g.addEdge(bad, "ok"), InvalidNameError);
      refusedUnchanged(g, () => g.addEdge("ok", bad), InvalidNameError);
      const lg = new LabeledDirectedGraph();
      expect(() => lg.addEdge(bad, "ok", "x")).toThrow(InvalidNameError);
      expect(() => lg.addEdge("ok", bad, "x")).toThrow(InvalidNameError);
      expect(() => lg.addEdge("ok", "ok", bad)).toThrow(InvalidLabelError);
      expect(lg.size).toBe(0);
    }
  });

  it("refuses a name that is not a string", () => {
    expect(() => new Graph().addNode(42 as unknown as string)).toThrow(InvalidNameError);
    expect(isValidName(undefined, 10)).toBe(false);
  });

  it("measures names in UTF-8 bytes, so a limit of 4 takes 'é€' (5 bytes) not", () => {
    const g = new Graph({ limits: { maxNameBytes: 4 } });
    g.addNode("abcd");
    g.addNode("\u{1f600}"); // 4 bytes
    expect(() => g.addNode("\u00e9\u20ac")).toThrow(InvalidNameError);
    expect(() => g.addNode("abcde")).toThrow(InvalidNameError);
    expect(utf8Length("\u00e9\u20ac\u{1f600}")).toBe(9);
  });

  it("labels have their own limit", () => {
    const lg = new LabeledDirectedGraph({ limits: { maxLabelBytes: 2 } });
    lg.addEdge("a", "b", "xy");
    expect(() => lg.addEdge("a", "b", "xyz")).toThrow(InvalidLabelError);
  });

  it("accepts the characters the contract leaves to data", () => {
    const g = new Graph();
    for (const name of ["__proto__", "constructor", "a b", '"', ";", "zero\u200bwidth", "rtl\u202e", "\u{1f600}"]) {
      g.addNode(name);
    }
    expect(g.size).toBe(8);
    expect(Object.getPrototypeOf(g.nodeProperties("__proto__"))).toBe(Object.prototype);
  });
});

describe("canonical order (S8, S10)", () => {
  it("orders by code point, not by UTF-16 unit", () => {
    // U+FFFD sorts before U+1F600 by code point; UTF-16 says the opposite.
    expect(["\u{1f600}", "\ufffd", "a", "\ue000"].sort(compareText)).toEqual(["a", "\ue000", "\ufffd", "\u{1f600}"]);
    expect(compareText("ab", "a")).toBeGreaterThan(0);
    expect(compareText("a", "a")).toBe(0);
    expect(compareText("\u{1f600}", "\u{1f601}")).toBeLessThan(0);
    expect(compareText("\u{1f600}", "b")).toBeGreaterThan(0);
  });

  it("nodes, edges and neighbours do not depend on insertion order", () => {
    const one = new Graph();
    const two = new Graph();
    const edges: [string, string][] = [["c", "a"], ["a", "\u{1f600}"], ["a", "\ufffd"], ["b", "a"]];
    for (const [x, y] of edges) one.addEdge(x, y);
    for (const [x, y] of [...edges].reverse()) two.addEdge(x, y);
    expect(snapshot(one)).toBe(snapshot(two));
    expect(one.successors("a")).toEqual(["\ufffd", "\u{1f600}"]);
    expect(one.predecessors("a")).toEqual(["b", "c"]);
    expect([...one.successorsWeighted("a").keys()]).toEqual(["\ufffd", "\u{1f600}"]);
    expect(one.toString()).toBe("Graph(nodes=5, edges=4)");
  });

  it("the topological order is the smallest one (S9)", () => {
    const g = new Graph();
    g.addNode("z");
    g.addEdge("m", "a");
    expect(g.topologicalSort()).toEqual(["m", "a", "z"]);
  });
});

describe("properties (S6, S7)", () => {
  it("refuses a malformed property input", () => {
    const g = new Graph();
    for (const bad of [null, 3, "x"]) {
      refusedUnchanged(g, () => g.addNode("a", bad as never), InvalidPropertyError);
    }
    refusedUnchanged(g, () => g.addNode("a", [["k"]] as never), InvalidPropertyError);
    refusedUnchanged(g, () => g.addNode("a", ["kv"] as never), InvalidPropertyError);
    refusedUnchanged(g, () => g.addNode("a", [["k", 1], ["k", 2]]), InvalidPropertyError);
  });

  it("refuses bad keys and values", () => {
    const g = new Graph({ limits: { maxValueBytes: 3 } });
    g.addEdge("a", "b");
    const bad: [string, unknown][] = [
      ["", 1], ["k\n", 1], ["k", Number.NaN], ["k", Number.POSITIVE_INFINITY], ["k", {}], ["k", [1]],
      ["k", undefined], ["k", "\ud800"], ["k", "abcd"], ["k", 1n],
    ];
    for (const [key, value] of bad) {
      const v = value as GraphPropertyValue;
      refusedUnchanged(g, () => g.setGraphProperty(key, v), InvalidPropertyError);
      refusedUnchanged(g, () => g.setNodeProperty("a", key, v), InvalidPropertyError);
      refusedUnchanged(g, () => g.setEdgeProperty("a", "b", key, v), InvalidPropertyError);
      refusedUnchanged(g, () => g.addNode("c", [[key, v]]), InvalidPropertyError);
    }
    // Any characters at all may be in a value, control characters included.
    g.setGraphProperty("k", "a\nb");
    expect(g.graphProperties().k).toBe("a\nb");
  });

  it("addEdge refuses 'weight' among its properties (S6)", () => {
    const g = new Graph();
    refusedUnchanged(g, () => g.addEdge("a", "b", 1, { weight: 2 }), InvalidPropertyError);
  });

  it("holds a '__proto__' key as data, given as pairs", () => {
    const g = new Graph();
    g.addNode("a", [["__proto__", "x"]]);
    expect(g.nodePropertyList("a")).toEqual([["__proto__", "x"]]);
    expect(Object.getOwnPropertyNames(g.nodeProperties("a"))).toEqual(["__proto__"]);
  });

  it("limits the number of properties in each list", () => {
    const g = new Graph({ limits: { maxProperties: 1 } });
    g.addEdge("a", "b", 1, { k: 1 });
    refusedUnchanged(g, () => g.addEdge("a", "b", 1, { j: 1 }), PropertyLimitExceededError);
    g.addEdge("a", "b", 1, { k: 2 }); // replacing a key is not a new property
    g.addNode("c", { x: 1 });
    refusedUnchanged(g, () => g.setNodeProperty("c", "y", 1), PropertyLimitExceededError);
    refusedUnchanged(g, () => g.addNode("d", { x: 1, y: 2 }), PropertyLimitExceededError);
    // The weight is not counted against the limit.
    expect(g.edgePropertyList("a", "b")).toEqual([["k", 2], ["weight", 1]]);
  });

  it("limits the bytes of all properties together, and frees them on removal", () => {
    // Each property costs its key's bytes plus its value's: text by UTF-8,
    // a number 8, a boolean 1, null 0. Key "k" + text "abc" = 4 bytes.
    const g = new Graph({ limits: { maxPropertyBytes: 8 }, allowSelfLoops: true });
    g.addNode("a", { k: "abc" });
    g.addEdge("a", "b", 1, { k: "abc" });
    refusedUnchanged(g, () => g.setGraphProperty("k", null), PropertyLimitExceededError);
    g.setNodeProperty("a", "k", "ab"); // a shorter value frees a byte
    g.setGraphProperty("k", null); // 1 byte: now exactly 8
    refusedUnchanged(g, () => g.setEdgeProperty("a", "b", "t", true), PropertyLimitExceededError);
    g.removeNodeProperty("a", "k"); // frees 3
    g.setEdgeProperty("a", "b", "t", true); // 2
    g.removeEdgeProperty("a", "b", "t"); // frees 2
    g.removeGraphProperty("k"); // frees 1
    g.removeGraphProperty("never-set"); // changes nothing
    g.addEdge("a", "a", 1, { s: "xyz" }); // a self-loop with 4 bytes
    g.removeNode("a"); // frees the self-loop's and the a -> b edge's properties
    expect(g.edgeCount).toBe(0);
    g.setGraphProperty("m", "abcdefg"); // all 8 bytes are free again
    expect(g.graphPropertyList()).toEqual([["m", "abcdefg"]]);
  });

  it("the property operations refuse a missing node or edge first", () => {
    const g = new Graph();
    expect(() => g.nodePropertyList("x")).toThrow(NodeNotFoundError);
    expect(() => g.setNodeProperty("x", "k", 1)).toThrow(NodeNotFoundError);
    expect(() => g.removeNodeProperty("x", "k")).toThrow(NodeNotFoundError);
    expect(() => g.edgePropertyList("x", "y")).toThrow(EdgeNotFoundError);
    expect(() => g.setEdgeProperty("x", "y", "k", 1)).toThrow(EdgeNotFoundError);
    expect(() => g.removeEdgeProperty("x", "y", "k")).toThrow(EdgeNotFoundError);
  });

  it("'weight' as an edge property is the weight; removing it resets to 1", () => {
    const g = new Graph();
    g.addEdge("a", "b", 3);
    expect(g.edgeProperties("a", "b")).toEqual({ weight: 3 });
    g.setEdgeProperty("a", "b", "weight", 5);
    expect(g.edgeWeight("a", "b")).toBe(5);
    g.removeEdgeProperty("a", "b", "weight");
    expect(g.edgeWeight("a", "b")).toBe(1);
    refusedUnchanged(g, () => g.setEdgeProperty("a", "b", "weight", "2"), InvalidWeightError);
  });
});

describe("errors are bare codes (S4, S5)", () => {
  it("every case has its contract code and a fixed message", () => {
    const cycle = (): void => {
      const g = new Graph();
      g.addEdge("a", "b");
      g.addEdge("b", "a");
      g.topologicalSort();
    };
    const cases: [() => unknown, string][] = [
      [() => new Graph({ limits: { maxNodes: -1 } }), "DG-001"],
      [() => new Graph().addNode(""), "DG-002"],
      [() => new LabeledDirectedGraph().addEdge("a", "b", ""), "DG-003"],
      [() => new Graph().addEdge("a", "b", Number.NaN), "DG-004"],
      [() => new Graph().setGraphProperty("", 1), "DG-005"],
      [() => toDot(new Graph(), { rankdir: "XX" as never }), "DG-006"],
      [() => new Graph().addEdge("a", "a"), "DG-007"],
      [() => new Graph().removeNode("a"), "DG-008"],
      [() => new Graph().removeEdge("a", "b"), "DG-009"],
      [cycle, "DG-010"],
      [() => new Graph({ limits: { maxNodes: 0 } }).addNode("a"), "DG-011"],
      [() => new Graph({ limits: { maxEdges: 0 } }).addEdge("a", "b"), "DG-012"],
      [() => new Graph({ limits: { maxProperties: 0 } }).setGraphProperty("k", 1), "DG-013"],
      [() => toDot(new Graph(), { maxOutputBytes: 1 }), "DG-014"],
    ];
    expect(Object.values(GraphErrorCode)).toEqual(cases.map(([, code]) => code));
    for (const [run, code] of cases) {
      let caught: unknown;
      try {
        run();
      } catch (error) {
        caught = error;
      }
      expect(caught instanceof DirectedGraphError).toBe(true);
      expect((caught as DirectedGraphError).code).toBe(code);
      // Its own fields are the code, the code's name and the class name:
      // fixed text, never anything the caller passed in.
      expect(Object.keys(caught as object).sort()).toEqual(["code", "codeName", "name"]);
      // Non-enumerable fields count too: `message` and `stack` only, and no
      // `cause` that could carry the caller's value.
      expect(Reflect.ownKeys(caught as object).map(String).sort())
        .toEqual(["code", "codeName", "message", "name", "stack"]);
      expect((caught as Error).cause).toBe(undefined);
      expect((caught as DirectedGraphError).codeName in GraphErrorCode).toBe(true);
    }
  });

  it("error classes and Graph are frozen, so no caller can replace a method (CI-S16)", () => {
    expect(Object.isFrozen(DirectedGraphError.prototype)).toBe(true);
    expect(Object.isFrozen(SelfLoopError)).toBe(true);
    expect(Object.isFrozen(Graph.prototype)).toBe(true);
    expect(Object.isFrozen(LabeledDirectedGraph.prototype)).toBe(true);
  });
});

describe("the labeled graph's rules (S2, S12)", () => {
  it("limits nodes and (from, to, label) triples, and changes nothing when it refuses", () => {
    const lg = new LabeledDirectedGraph({ limits: { maxNodes: 2, maxEdges: 2 } });
    lg.addEdge("a", "b", "x");
    lg.addEdge("a", "b", "x"); // already there: not counted twice
    lg.addEdge("a", "b", "y");
    expect(lg.edgeCount).toBe(2);
    expect(() => lg.addEdge("a", "c", "x")).toThrow(NodeLimitExceededError);
    expect(() => lg.addEdge("b", "a", "x")).toThrow(EdgeLimitExceededError);
    expect(lg.edges()).toEqual([["a", "b", "x"], ["a", "b", "y"]]);
    expect(lg.limits.maxEdges).toBe(2);
  });

  it("removing a node drops its labeled edges both ways, self-loops included", () => {
    const lg = new LabeledDirectedGraph();
    lg.addEdge("a", "a", "loop");
    lg.addEdge("a", "b", "x");
    lg.addEdge("c", "a", "y");
    lg.addEdge("c", "a", "z");
    lg.removeNode("a");
    expect(lg.edges()).toEqual([]);
    expect(lg.edgeCount).toBe(0);
    expect(lg.nodes()).toEqual(["b", "c"]);
    expect(() => lg.removeNode("a")).toThrow(NodeNotFoundError);
  });

  it("queries in canonical order, with and without a label", () => {
    const lg = new LabeledDirectedGraph();
    lg.addEdge("s", "\u{1f600}", "x");
    lg.addEdge("s", "\ufffd", "x");
    lg.addEdge("s", "b", "y");
    lg.addEdge("b", "\ufffd", "x");
    expect(lg.successors("s")).toEqual(["b", "\ufffd", "\u{1f600}"]);
    expect(lg.successors("s", "x")).toEqual(["\ufffd", "\u{1f600}"]);
    expect(lg.predecessors("\ufffd", "x")).toEqual(["b", "s"]);
    expect(lg.predecessors("\ufffd")).toEqual(["b", "s"]);
    expect([...lg.transitiveDependents("\ufffd")]).toEqual(["b", "s"]);
    expect(lg.findCycle()).toBe(null);
  });

  it("underlying() is a copy: changing it leaves the labeled graph alone", () => {
    const lg = new LabeledDirectedGraph();
    lg.addEdge("a", "b", "x");
    const g = lg.underlying();
    g.removeNode("a");
    expect(lg.hasEdge("a", "b")).toBe(true);
    expect(g.allowSelfLoops).toBe(true);
  });
});

describe("render options are checked before nodes (section 5)", () => {
  it("refuses a nodeAttrs that is not a Map, and a graph name that is not text", () => {
    const g = new Graph();
    g.addNode("a");
    expect(() => toDot(g, { nodeAttrs: { a: {} } as never })).toThrow(InvalidOptionError);
    expect(() => toDot(g, { nodeAttrs: new Map([["a", null as never]]) })).toThrow(InvalidOptionError);
    expect(() => toDot(g, { nodeAttrs: new Map([["a", { shape: 3 as never }]]) })).toThrow(InvalidOptionError);
    expect(() => toDot(g, { name: 7 as never })).toThrow(InvalidOptionError);
    // A bad option wins over an unknown node.
    expect(() => toDot(g, { initial: "zz", maxOutputBytes: -1 })).toThrow(InvalidOptionError);
    expect(() => toDot(g, { nodeAttrs: new Map([["zz", { shape: "box" }]]) })).toThrow(NodeNotFoundError);
  });
});

describe("the step meter", () => {
  it("ignores a meter that is not a function", () => {
    const g = new Graph({ meter: "not a function" as never });
    g.addEdge("a", "b");
    expect(g.topologicalSort()).toEqual(["a", "b"]);
  });
});
