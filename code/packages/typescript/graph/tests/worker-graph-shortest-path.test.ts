import assert from "node:assert/strict";
import { test } from "node:test";
import { shortestPath } from "../src/algorithms.js";
import { Graph, GraphRepr } from "../src/graph.js";
import { WorkerGraph } from "../src/worker-graph.js";

for (const repr of [GraphRepr.ADJACENCY_LIST, GraphRepr.ADJACENCY_MATRIX]) {
  test(`WorkerGraph ${repr}: shortest path follows ordinary branch and tie semantics`, async () => {
    const owner = new WorkerGraph(repr);
    const ordinary = new Graph<string>(repr);
    try {
      async function parity(start: string, end: string): Promise<string[]> {
        const revision = (await owner.snapshot()).revision;
        const actual = await owner.shortestPath(start, end);
        assert.deepEqual(actual, shortestPath(ordinary, start, end));
        assert.equal((await owner.snapshot()).revision, revision);
        return actual;
      }
      assert.deepEqual(await parity("missing", "missing"), []);
      for (const label of ["A", "B", "C", "D", "isolated", "é", "e\u0301"]) {
        await owner.addNode(label);
        ordinary.addNode(label);
      }
      assert.deepEqual(await parity("A", "A"), ["A"]);
      assert.deepEqual(await parity("A", "isolated"), []);
      for (const [left, right, weight] of [
        ["A", "B", 1], ["B", "D", 1], ["A", "C", 1], ["C", "D", 1],
        ["A", "é", 1], ["A", "e\u0301", 1],
      ] as const) {
        await owner.addEdge(left, right, weight);
        ordinary.addEdge(left, right, weight);
      }
      await parity("A", "D"); // all-unit BFS with tied routes
      await parity("A", "é"); // locale-collation tie
      await owner.addEdge("isolated", "C", 3);
      ordinary.addEdge("isolated", "C", 3);
      await parity("A", "D"); // global nonunit edge selects Dijkstra
      await owner.setEdgeProperty("A", "C", "weight", 0);
      ordinary.setEdgeProperty("A", "C", "weight", 0);
      assert.deepEqual(await parity("A", "D"), ["A", "C", "D"]);
      const detached = await owner.shortestPath("A", "D");
      detached.push("caller edit");
      assert.deepEqual(await parity("A", "D"), ["A", "C", "D"]);
      await owner.removeEdge("A", "C");
      ordinary.removeEdge("A", "C");
      await parity("A", "D");
      await owner.addEdge("A", "C", 0);
      ordinary.addEdge("A", "C", 0);
      await parity("A", "D");
      await assert.rejects(owner.shortestPath({ boxed: "A" } as unknown as string, "D"), /primitive strings/);
      await assert.rejects(owner.shortestPath("A", { boxed: "D" } as unknown as string), /primitive strings/);
    } finally {
      await owner.close();
    }
    await assert.rejects(owner.shortestPath("A", "D"), /closed/);
  });

  test(`WorkerGraph ${repr}: finite input can overflow every path sum`, async () => {
    const owner = new WorkerGraph(repr);
    const ordinary = new Graph<string>(repr);
    try {
      await owner.addEdge("A", "B", Number.MAX_VALUE);
      ordinary.addEdge("A", "B", Number.MAX_VALUE);
      await owner.addEdge("B", "C", Number.MAX_VALUE);
      ordinary.addEdge("B", "C", Number.MAX_VALUE);
      await owner.addNode("isolated");
      ordinary.addNode("isolated");
      assert.throws(() => shortestPath(ordinary, "A", "C"), /Every path sum.*overflows/);
      await assert.rejects(owner.shortestPath("A", "C"), (error: unknown) =>
        error instanceof Error && error.constructor === Error &&
        error.message === "Every path sum from start to end overflows Number");
      assert.deepEqual(await owner.shortestPath("A", "isolated"), []);
      await owner.addEdge("A", "C", 0);
      assert.deepEqual(await owner.shortestPath("A", "C"), ["A", "C"]);
    } finally {
      await owner.close();
    }
  });
}
