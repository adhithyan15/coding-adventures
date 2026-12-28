/**
 * Regression tests for the graph half of GitHub issue #22602, found while
 * writing the package's Warrant contract
 * (code/specs/contracts/directed-graph/). One `describe` per item, numbered
 * as in the issue (items 4 to 7, the renderers, are in
 * hardening-render.test.ts). Each defect's tests failed before its fix.
 */

import { describe, expect, it } from "@coding-adventures/test-bootstrap";
import {
  CycleError,
  Graph,
  LabeledDirectedGraph,
} from "../../../../packages/typescript/directed-graph/src/index.js";

/** A graph built from "from, to" pairs. */
function graphOf(edges: [string, string][], allowSelfLoops = false): Graph {
  const g = new Graph({ allowSelfLoops });
  for (const [from, to] of edges) g.addEdge(from, to);
  return g;
}

/** n0 -> n1 -> ... -> n(length-1), and back to n0 if `closed`. */
function chain(length: number, closed = false): Graph {
  const g = new Graph();
  for (let i = 0; i + 1 < length; i++) g.addEdge(`n${i}`, `n${i + 1}`);
  if (closed) g.addEdge(`n${length - 1}`, "n0");
  return g;
}

/** The cycle that `run` reports, or a failure if it reports none. */
function cycleFrom(run: () => unknown): string[] {
  try {
    run();
  } catch (error) {
    if (error instanceof CycleError) return error.cycle;
    throw error;
  }
  throw new Error("expected a CycleError");
}

// ---------------------------------------------------------------------------
describe("1. a cycle names each node once, then the first again", () => {
  const triangle: [string, string][] = [["A", "B"], ["B", "C"], ["C", "A"]];

  it("three nodes, from both sorting methods", () => {
    const g = graphOf(triangle);
    expect(cycleFrom(() => g.topologicalSort())).toEqual(["A", "B", "C", "A"]);
    expect(cycleFrom(() => g.independentGroups())).toEqual(["A", "B", "C", "A"]);
  });

  it("a self-loop is [v, v]", () => {
    const g = graphOf([["A", "A"]], true);
    expect(cycleFrom(() => g.topologicalSort())).toEqual(["A", "A"]);
    expect(g.hasCycle()).toBeTruthy();
  });

  it("leaves out the tail that leads into the cycle", () => {
    const g = graphOf([["0", "A"], ...triangle]);
    expect(cycleFrom(() => g.topologicalSort())).toEqual(["A", "B", "C", "A"]);
  });

  it("does not take a finished branch for part of the path", () => {
    const g = graphOf([["A", "B"], ["A", "C"], ["C", "B"], ["C", "A"]]);
    expect(cycleFrom(() => g.topologicalSort())).toEqual(["A", "C", "A"]);
  });
});

// ---------------------------------------------------------------------------
describe("2. a chain of 100,000 nodes needs no call stack (CWE-674)", () => {
  const LENGTH = 100_000;

  it("acyclic: hasCycle is false and the sort is complete", () => {
    const g = chain(LENGTH);
    expect(g.hasCycle()).toBeFalsy();
    expect(g.topologicalSort().length).toBe(LENGTH);
  });

  it("cyclic: hasCycle is true and the sorts raise CycleError", () => {
    const g = chain(LENGTH, true);
    expect(g.hasCycle()).toBeTruthy();
    expect(cycleFrom(() => g.topologicalSort()).length).toBe(LENGTH + 1);
    expect(cycleFrom(() => g.independentGroups()).length).toBe(LENGTH + 1);
  });
});

// ---------------------------------------------------------------------------
describe("3. names containing NUL do not share an edge key (CWE-1289)", () => {
  // Joined with NUL, both pairs spelled "a\0b\0c".
  const first: [string, string] = ["a\0b", "c"];
  const second: [string, string] = ["a", "b\0c"];

  it("keeps the edge properties of the two edges apart", () => {
    const g = graphOf([first, second]);
    g.setEdgeProperty(...first, "owner", "first");
    g.setEdgeProperty(...second, "owner", "second");
    expect(g.edgeProperties(...first).owner).toBe("first");
    g.removeEdge(...second);
    expect(g.edgeProperties(...first).owner).toBe("first");
    g.removeNode("c");
    expect(g.edges()).toEqual([]);
  });

  it("keeps the labels of the two edges apart", () => {
    const g = new LabeledDirectedGraph();
    g.addEdge(...first, "x");
    g.addEdge(...second, "y");
    expect(g.edges()).toEqual([["a", "b\0c", "y"], ["a\0b", "c", "x"]]);
    expect(g.labels(...first)).toEqual(new Set(["x"]));
    expect(g.hasEdge(...first, "y")).toBeFalsy();
    expect(g.successors("a", "x")).toEqual([]);
    expect(g.predecessors("c", "y")).toEqual([]);
    g.removeNode("c");
    expect(g.edges()).toEqual([["a", "b\0c", "y"]]);
  });
});

// ---------------------------------------------------------------------------
describe("8. a closure never contains its start node", () => {
  const cycle: [string, string][] = [["A", "B"], ["B", "C"], ["C", "A"]];

  it("on a cycle", () => {
    const g = graphOf(cycle);
    expect(g.transitiveClosure("A")).toEqual(new Set(["B", "C"]));
    expect(g.transitiveDependents("A")).toEqual(new Set(["B", "C"]));
  });

  it("on a self-loop", () => {
    const g = graphOf([["A", "A"]], true);
    expect(g.transitiveClosure("A")).toEqual(new Set());
    expect(g.transitiveDependents("A")).toEqual(new Set());
  });

  it("in a labeled graph", () => {
    const g = new LabeledDirectedGraph();
    for (const [from, to] of cycle) g.addEdge(from, to, "x");
    expect(g.transitiveClosure("A")).toEqual(new Set(["B", "C"]));
  });

  it("but affectedNodes still contains the changed node", () => {
    expect(graphOf(cycle).affectedNodes(new Set(["A"]))).toEqual(
      new Set(["A", "B", "C"]),
    );
  });
});

// ---------------------------------------------------------------------------
describe("9. __proto__ is an ordinary property key (CWE-1321)", () => {
  /** The bag holds an own property "__proto__" and is still a plain object. */
  function check(bag: object, value: unknown): void {
    expect(Object.keys(bag)).toContain("__proto__");
    expect(Object.getOwnPropertyDescriptor(bag, "__proto__")?.value).toBe(value);
    expect(Object.getPrototypeOf(bag) === Object.prototype).toBeTruthy();
  }
  // An object literal cannot express this key; parsed JSON can.
  const parsed = (value: string) => JSON.parse(`{"__proto__": ${value}}`);

  it("graph properties", () => {
    const g = new Graph();
    g.setGraphProperty("__proto__", null);
    check(g.graphProperties(), null);
    g.removeGraphProperty("__proto__");
    expect(Object.keys(g.graphProperties())).toEqual([]);
  });

  it("node properties, set one at a time or given to addNode", () => {
    const g = new Graph();
    g.addNode("A");
    g.setNodeProperty("A", "__proto__", 1);
    check(g.nodeProperties("A"), 1);
    g.addNode("B", parsed("null"));
    check(g.nodeProperties("B"), null);
    g.removeNodeProperty("B", "__proto__");
    expect(Object.keys(g.nodeProperties("B"))).toEqual([]);
  });

  it("edge properties, set one at a time or given to addEdge", () => {
    const g = new Graph();
    g.addEdge("A", "B");
    g.setEdgeProperty("A", "B", "__proto__", "v");
    check(g.edgeProperties("A", "B"), "v");
    g.addEdge("B", "C", 2, parsed("null"));
    check(g.edgeProperties("B", "C"), null);
    g.removeEdgeProperty("B", "C", "__proto__");
    expect(g.edgeProperties("B", "C")).toEqual({ weight: 2 });
    g.removeEdgeProperty("B", "C", "weight");
    expect(g.edgeWeight("B", "C")).toBe(1);
  });
});

// ---------------------------------------------------------------------------
describe("10. affectedNodes is linear and no queue uses shift() (CWE-407)", () => {
  // Both tests count work instead of timing it, so they cannot be flaky.

  it("expands each node once, however many nodes changed", () => {
    const LENGTH = 1000;
    const g = chain(LENGTH);
    // Count how often a node's predecessor list is looked up.
    const reverse = (g as unknown as { _reverse: Map<string, unknown> })._reverse;
    const get = reverse.get.bind(reverse);
    let lookups = 0;
    reverse.get = (key: string) => {
      lookups += 1;
      return get(key);
    };
    const changed = new Set(g.nodes());
    expect(g.affectedNodes(changed).size).toBe(LENGTH);
    expect(lookups).toBeLessThanOrEqual(LENGTH);
  });

  it("reads queues by index in every traversal", () => {
    const g = chain(100);
    const shift = Array.prototype.shift;
    let shifts = 0;
    Array.prototype.shift = function (this: unknown[]) {
      shifts += 1;
      return shift.call(this);
    };
    try {
      g.topologicalSort();
      g.independentGroups();
      g.hasCycle();
      g.transitiveClosure("n0");
      g.transitiveDependents("n99");
      g.affectedNodes(new Set(["n99"]));
    } finally {
      Array.prototype.shift = shift;
    }
    expect(shifts).toBe(0);
  });
});
