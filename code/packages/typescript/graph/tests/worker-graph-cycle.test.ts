import assert from "node:assert/strict";
import { test } from "node:test";
import { hasCycle } from "../src/algorithms.js";
import { Graph, GraphRepr } from "../src/graph.js";
import { WorkerGraph } from "../src/worker-graph.js";

for (const repr of [GraphRepr.ADJACENCY_LIST, GraphRepr.ADJACENCY_MATRIX]) {
  test(`WorkerGraph ${repr}: cycle reads match ordinary graph and do not advance revision`, async () => {
    const owner = new WorkerGraph(repr);
    const ordinary = new Graph<string>(repr);
    try {
      async function parity(): Promise<void> {
        const before = (await owner.snapshot()).revision;
        assert.equal(await owner.hasCycle(), hasCycle(ordinary));
        assert.equal((await owner.snapshot()).revision, before);
      }
      await parity(); // empty
      for (const label of ["A", "B", "C", "isolated", "nul\0label", "é", "e\u0301"]) {
        await owner.addNode(label);
        ordinary.addNode(label);
      }
      await parity(); // isolates
      for (const [left, right, weight] of [
        ["A", "B", 0], ["B", "C", 1], ["C", "nul\0label", 2],
      ] as const) {
        await owner.addEdge(left, right, weight);
        ordinary.addEdge(left, right, weight);
        await parity(); // a forest, including a present zero-weight edge
      }
      await owner.addEdge("C", "A", 0);
      ordinary.addEdge("C", "A", 0);
      await parity(); // triangle
      assert.equal(await owner.hasCycle(), true);
      await owner.removeEdge("A", "C");
      ordinary.removeEdge("A", "C");
      await parity(); // cycle broken
      assert.equal(await owner.hasCycle(), false);
      await owner.addEdge("C", "C", 0);
      ordinary.addEdge("C", "C", 0);
      await parity(); // self-loop
      assert.equal(await owner.hasCycle(), true);
      await owner.removeEdge("C", "C");
      ordinary.removeEdge("C", "C");
      await parity();
      await owner.addEdge("é", "e\u0301", 1);
      ordinary.addEdge("é", "e\u0301", 1);
      await parity();
      await owner.removeNode("B");
      ordinary.removeNode("B");
      await parity();
      await owner.addEdge("A", "C", 1);
      ordinary.addEdge("A", "C", 1);
      await parity();
    } finally {
      await owner.close();
    }
    await assert.rejects(owner.hasCycle(), /closed/);
  });
}
