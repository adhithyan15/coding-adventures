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
  InvalidNameError,
  LabeledDirectedGraph,
} from "@coding-adventures/directed-graph/src/index.js";

/** A graph built from "from, to" pairs. */
function graphOf(edges: [string, string][], allowSelfLoops = false): Graph {
  const g = new Graph({ allowSelfLoops });
  for (const [from, to] of edges) g.addEdge(from, to);
  return g;
}

/** n0 -> n1 -> ... -> n(length-1), and back to n0 if `closed`. The default
 * node limit is 65,536, so a longer chain raises it. */
function chain(length: number, closed = false): Graph {
  const g = new Graph({ limits: { maxNodes: length, maxEdges: length } });
  for (let i = 0; i + 1 < length; i++) g.addEdge(`n${i}`, `n${i + 1}`);
  if (closed) g.addEdge(`n${length - 1}`, "n0");
  return g;
}

/** `run` must raise a bare CycleError; the cycle itself is then asked of
 * `findCycle()`, which returns it as data (contract S4, S11). */
function cycleFrom(g: Graph, run: () => unknown): string[] {
  try {
    run();
  } catch (error) {
    if (error instanceof CycleError) return g.findCycle() as string[];
    throw error;
  }
  throw new Error("expected a CycleError");
}

// ---------------------------------------------------------------------------
describe("1. a cycle names each node once, then the first again", () => {
  const triangle: [string, string][] = [["A", "B"], ["B", "C"], ["C", "A"]];

  it("three nodes, from both sorting methods", () => {
    const g = graphOf(triangle);
    expect(cycleFrom(g, () => g.topologicalSort())).toEqual(["A", "B", "C", "A"]);
    expect(cycleFrom(g, () => g.independentGroups())).toEqual(["A", "B", "C", "A"]);
  });

  it("a self-loop is [v, v]", () => {
    const g = graphOf([["A", "A"]], true);
    expect(cycleFrom(g, () => g.topologicalSort())).toEqual(["A", "A"]);
    expect(g.hasCycle()).toBeTruthy();
  });

  it("leaves out the tail that leads into the cycle", () => {
    const g = graphOf([["0", "A"], ...triangle]);
    expect(cycleFrom(g, () => g.topologicalSort())).toEqual(["A", "B", "C", "A"]);
  });

  it("does not take a finished branch for part of the path", () => {
    const g = graphOf([["A", "B"], ["A", "C"], ["C", "B"], ["C", "A"]]);
    expect(cycleFrom(g, () => g.topologicalSort())).toEqual(["A", "C", "A"]);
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
    expect(cycleFrom(g, () => g.topologicalSort()).length).toBe(LENGTH + 1);
    expect(cycleFrom(g, () => g.independentGroups()).length).toBe(LENGTH + 1);
  });
});

// ---------------------------------------------------------------------------
describe("3. names containing a separator do not share an edge key (CWE-1289)", () => {
  // NUL is no longer a valid name character (contract S2), but any separator a
  // joined key could use can still occur inside a name. Joined with "/", both
  // pairs are spelled "a/b/c".
  const first: [string, string] = ["a/b", "c"];
  const second: [string, string] = ["a", "b/c"];

  it("refuses NUL in a name outright", () => {
    expect(() => new Graph().addNode("a\0b")).toThrow(InvalidNameError);
    expect(() => new LabeledDirectedGraph().addEdge("a\0b", "c", "x")).toThrow(InvalidNameError);
  });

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
    expect(g.edges()).toEqual([["a", "b/c", "y"], ["a/b", "c", "x"]]);
    expect(g.labels(...first)).toEqual(new Set(["x"]));
    expect(g.hasEdge(...first, "y")).toBeFalsy();
    expect(g.successors("a", "x")).toEqual([]);
    expect(g.predecessors("c", "y")).toEqual([]);
    g.removeNode("c");
    expect(g.edges()).toEqual([["a", "b/c", "y"]]);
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
describe("10. traversals are linear in the graph's size (CWE-407)", () => {
  // Work is counted with the graph's injected step meter, not timed, so these
  // cannot be flaky, and nothing is patched (CI-S16). The contract's bound is
  // steps <= 32 * (nodes + edges) + a constant; these check a far tighter one.

  /** A chain with a step counter; returns the graph and a reader. */
  function metered(length: number): { g: Graph; steps: () => number } {
    let units = 0;
    const g = new Graph({ limits: { maxNodes: length, maxEdges: length }, meter: (n) => { units += n; } });
    for (let i = 0; i + 1 < length; i++) g.addEdge(`n${i}`, `n${i + 1}`);
    return { g, steps: () => units };
  }

  it("affectedNodes expands each node once, however many nodes changed", () => {
    const LENGTH = 1000;
    const { g, steps } = metered(LENGTH);
    expect(g.affectedNodes(new Set(g.nodes())).size).toBe(LENGTH);
    // one step per node expanded and per edge looked at: n + (n - 1)
    expect(steps()).toBeLessThanOrEqual(2 * LENGTH);
  });

  it("every traversal stays within a small multiple of nodes + edges", () => {
    const LENGTH = 1000;
    for (const run of [
      (g: Graph) => g.topologicalSort(),
      (g: Graph) => g.independentGroups(),
      (g: Graph) => g.hasCycle(),
      (g: Graph) => g.findCycle(),
      (g: Graph) => g.transitiveClosure("n0"),
      (g: Graph) => g.transitiveDependents(`n${LENGTH - 1}`),
      (g: Graph) => g.affectedNodes(["n999"]),
    ]) {
      const { g, steps } = metered(LENGTH);
      run(g);
      expect(steps()).toBeGreaterThan(0); // the meter saw the work
      expect(steps()).toBeLessThanOrEqual(4 * (2 * LENGTH));
    }
  });

  it("a quadratic traversal would be caught: the meter counts every repeat", () => {
    // Negative control: one search per changed node (the bug this guards
    // against) costs about n^2 / 2 steps on a chain.
    const LENGTH = 200;
    const { g, steps } = metered(LENGTH);
    for (const n of g.nodes()) g.transitiveDependents(n);
    expect(steps()).toBeGreaterThan(4 * (2 * LENGTH));
  });

  it("a chain at the node limit is sorted without the call stack (CWE-674)", () => {
    const LENGTH = 65_536;
    const { g } = metered(LENGTH);
    expect(g.topologicalSort().length).toBe(LENGTH);
    expect(g.affectedNodes(["n65535"]).size).toBe(LENGTH);
  });
});
