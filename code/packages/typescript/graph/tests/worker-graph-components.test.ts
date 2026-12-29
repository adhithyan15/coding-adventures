import assert from "node:assert/strict";
import { test } from "node:test";
import { connectedComponents, isConnected } from "../src/algorithms.js";
import { Graph, GraphRepr } from "../src/graph.js";
import { WorkerGraph } from "../src/worker-graph.js";

function ordinaryComponents(graph: Graph<string>): string[][] {
  return connectedComponents(graph).map((component) => [...component]);
}

for (const repr of [GraphRepr.ADJACENCY_LIST, GraphRepr.ADJACENCY_MATRIX]) {
  test(`WorkerGraph ${repr}: connectivity and detached components follow ordinary algorithms`, async () => {
    const owner = new WorkerGraph(repr);
    const ordinary = new Graph<string>(repr);
    try {
      assert.equal(await owner.isConnected(), true);
      assert.deepEqual(await owner.connectedComponents(), []);
      assert.equal((await owner.snapshot()).revision, 0);
      for (const label of ["C", "A", "B", "nul\0label"]) {
        await owner.addNode(label);
        ordinary.addNode(label);
      }
      assert.equal(await owner.isConnected(), isConnected(ordinary));
      assert.deepEqual(await owner.connectedComponents(), ordinaryComponents(ordinary));
      for (const [left, right, weight] of [
        ["A", "B", 0], ["B", "B", 0], ["B", "C", 2], ["C", "nul\0label", 1],
      ] as const) {
        await owner.addEdge(left, right, weight);
        ordinary.addEdge(left, right, weight);
        assert.equal(await owner.isConnected(), isConnected(ordinary));
        assert.deepEqual(await owner.connectedComponents(), ordinaryComponents(ordinary));
      }
      const before = (await owner.snapshot()).revision;
      const detached = await owner.connectedComponents();
      detached[0][0] = "caller edit";
      detached[0].push("extra");
      detached.push(["new component"]);
      assert.deepEqual(await owner.connectedComponents(), ordinaryComponents(ordinary));
      assert.equal((await owner.snapshot()).revision, before);
      await owner.removeEdge("B", "C");
      ordinary.removeEdge("B", "C");
      assert.equal(await owner.isConnected(), isConnected(ordinary));
      assert.deepEqual(await owner.connectedComponents(), ordinaryComponents(ordinary));
      await owner.addEdge("C", "B", 0);
      ordinary.addEdge("C", "B", 0);
      await owner.removeNode("A");
      ordinary.removeNode("A");
      await owner.addNode("A");
      ordinary.addNode("A");
      assert.equal(await owner.isConnected(), isConnected(ordinary));
      assert.deepEqual(await owner.connectedComponents(), ordinaryComponents(ordinary));
    } finally {
      await owner.close();
    }
    await assert.rejects(owner.isConnected(), /closed/);
    await assert.rejects(owner.connectedComponents(), /closed/);
  });

  test(`WorkerGraph ${repr}: collation ties preserve representation-specific component order`, async () => {
    const owner = new WorkerGraph(repr);
    const ordinary = new Graph<string>(repr);
    const composed = "é";
    const decomposed = "e\u0301";
    assert.notEqual(composed, decomposed);
    assert.equal(composed.localeCompare(decomposed), 0);
    try {
      for (const label of ["root", composed, decomposed, "other"]) {
        await owner.addNode(label);
        ordinary.addNode(label);
      }
      await owner.addEdge("root", decomposed, 0);
      ordinary.addEdge("root", decomposed, 0);
      await owner.addEdge("root", composed, 1);
      ordinary.addEdge("root", composed, 1);
      assert.deepEqual(await owner.connectedComponents(), ordinaryComponents(ordinary));
      assert.equal(await owner.isConnected(), false);
      await owner.addEdge("other", "root", 2);
      ordinary.addEdge("other", "root", 2);
      assert.deepEqual(await owner.connectedComponents(), ordinaryComponents(ordinary));
      assert.equal(await owner.isConnected(), true);
    } finally {
      await owner.close();
    }
  });
}
