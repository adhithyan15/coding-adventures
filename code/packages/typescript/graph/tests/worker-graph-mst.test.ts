import assert from "node:assert/strict";
import { test } from "node:test";
import { minimumSpanningTree } from "../src/algorithms.js";
import { Graph, GraphRepr } from "../src/graph.js";
import { WorkerGraph } from "../src/worker-graph.js";

for (const repr of [GraphRepr.ADJACENCY_LIST, GraphRepr.ADJACENCY_MATRIX]) {
  test(`WorkerGraph ${repr}: MST matches ordinary order, weights, and errors`, async () => {
    const owner = new WorkerGraph(repr);
    const ordinary = new Graph<string>(repr);
    try {
      async function parity(): Promise<Array<[string, string, number]>> {
        const revision = (await owner.snapshot()).revision;
        const actual = await owner.minimumSpanningTree();
        assert.deepEqual(actual, [...minimumSpanningTree(ordinary)]);
        assert.equal((await owner.snapshot()).revision, revision);
        return actual;
      }
      assert.deepEqual(await parity(), []); // empty
      for (const label of ["A", "B", "C", "é", "e\u0301"]) {
        await owner.addNode(label);
        ordinary.addNode(label);
      }
      assert.deepEqual(await parity(), []); // edgeless isolates
      await owner.addEdge("A", "A", 0);
      ordinary.addEdge("A", "A", 0);
      await assert.rejects(owner.minimumSpanningTree(), /minimumSpanningTree: graph is not connected/);
      assert.throws(() => minimumSpanningTree(ordinary), /minimumSpanningTree: graph is not connected/);
      for (const [left, right, weight] of [
        ["A", "B", 0], ["B", "C", 1], ["A", "C", 1],
        ["A", "é", 2], ["A", "e\u0301", 2],
      ] as const) {
        await owner.addEdge(left, right, weight);
        ordinary.addEdge(left, right, weight);
      }
      const first = await parity(); // zero weight, tie and collation tie
      assert.equal(first.length, 4);
      first[0][0] = "caller edit";
      first.pop();
      assert.equal((await parity()).length, 4); // outer and inner arrays detached
      await owner.setEdgeProperty("A", "C", "weight", 0);
      ordinary.setEdgeProperty("A", "C", "weight", 0);
      await parity();
      await owner.removeEdge("A", "B");
      ordinary.removeEdge("A", "B");
      await parity();
      await owner.addEdge("B", "A", 1);
      ordinary.addEdge("B", "A", 1);
      await parity();
      await owner.removeNode("é");
      ordinary.removeNode("é");
      await parity();
    } finally {
      await owner.close();
    }
    await assert.rejects(owner.minimumSpanningTree(), /closed/);
  });

  test(`WorkerGraph ${repr}: one self-loop and finite weights with overflowing total`, async () => {
    const owner = new WorkerGraph(repr);
    try {
      await owner.addEdge("only", "only", 0);
      assert.deepEqual(await owner.minimumSpanningTree(), []);
      await owner.addEdge("only", "B", Number.MAX_VALUE);
      await owner.addEdge("B", "C", Number.MAX_VALUE);
      const tree = await owner.minimumSpanningTree();
      assert.equal(tree.length, 2);
      assert.equal(tree[0][2], Number.MAX_VALUE);
      assert.equal(tree[1][2], Number.MAX_VALUE);
      assert.equal(tree.reduce((sum, edge) => sum + edge[2], 0), Infinity);
    } finally {
      await owner.close();
    }
  });
}
