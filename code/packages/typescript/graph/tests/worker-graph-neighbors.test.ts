import assert from "node:assert/strict";
import { test } from "node:test";
import { Worker } from "node:worker_threads";
import { GraphRepr } from "../src/graph.js";
import { WorkerGraph } from "../src/worker-graph.js";

for (const repr of [GraphRepr.ADJACENCY_LIST, GraphRepr.ADJACENCY_MATRIX]) {
  test(`WorkerGraph ${repr}: ordered detached neighbor reads`, async () => {
    const owner = new WorkerGraph(repr);
    try {
      assert.equal(await owner.addNode("A"), 1);
      assert.equal(await owner.addNode("B"), 2);
      assert.equal(await owner.addNode("C"), 3);
      assert.deepEqual(await owner.neighbors("A"), []);
      assert.deepEqual(await owner.neighborsWeighted("A"), []);
      assert.equal(await owner.degree("A"), 0);
      assert.equal(await owner.addEdge("A", "C", 0), 4);
      assert.equal(await owner.addEdge("B", "A", 2), 5);
      const first = repr === GraphRepr.ADJACENCY_LIST ? ["C", "B"] : ["B", "C"];
      assert.deepEqual(await owner.neighbors("A"), first);
      assert.deepEqual(await owner.neighborsWeighted("A"), first.map((label) => [label, label === "C" ? 0 : 2]));
      assert.equal(await owner.degree("A"), 2);
      const labels = await owner.neighbors("A");
      labels[0] = "caller edit";
      labels.push("caller extra");
      const weighted = await owner.neighborsWeighted("A");
      weighted[0][0] = "caller edit";
      weighted[0][1] = 99;
      weighted.push(["caller extra", 99]);
      assert.deepEqual(await owner.neighbors("A"), first);
      assert.deepEqual(await owner.neighborsWeighted("A"), first.map((label) => [label, label === "C" ? 0 : 2]));
      assert.equal(await owner.addEdge("A", "A", 1), 6);
      assert.equal(await owner.degree("A"), 3); // self-loop counts once
      assert.deepEqual(await owner.neighbors("A"), repr === GraphRepr.ADJACENCY_LIST
        ? ["C", "B", "A"] : ["A", "B", "C"]);
      assert.equal(await owner.removeEdge("A", "C"), 7);
      assert.equal(await owner.addEdge("C", "A", 0), 8);
      assert.deepEqual(await owner.neighbors("A"), repr === GraphRepr.ADJACENCY_LIST
        ? ["B", "A", "C"] : ["A", "B", "C"]);
      assert.equal(await owner.removeNode("B"), 9);
      assert.equal(await owner.addNode("B"), 10);
      assert.equal(await owner.addEdge("B", "A", 2), 11);
      assert.deepEqual(await owner.neighbors("A"), repr === GraphRepr.ADJACENCY_LIST
        ? ["A", "C", "B"] : ["A", "C", "B"]);
      assert.deepEqual(await owner.neighborsWeighted("C"), [["A", 0]]);
      assert.equal((await owner.snapshot()).revision, 11);
      await assert.rejects(owner.neighbors("missing"), /Node not found/);
      await assert.rejects(owner.neighborsWeighted("missing"), /Node not found/);
      await assert.rejects(owner.degree("missing"), /Node not found/);
      assert.equal((await owner.snapshot()).revision, 11);
      const bad = owner as unknown as {
        neighbors(label: unknown): Promise<string[]>;
        neighborsWeighted(label: unknown): Promise<Array<[string, number]>>;
        degree(label: unknown): Promise<number>;
      };
      await assert.rejects(bad.neighbors(new String("A")), /primitive strings/);
      await assert.rejects(bad.neighborsWeighted(new String("A")), /primitive strings/);
      await assert.rejects(bad.degree(new String("A")), /primitive strings/);
      assert.equal((await owner.snapshot()).revision, 11);
    } finally {
      await owner.close();
    }
  });
}

test("WorkerGraph runner rejects boxed neighbor label and continues", async () => {
  const worker = new Worker(new URL("../src/worker-graph-runner.js", import.meta.url), {
    workerData: GraphRepr.ADJACENCY_LIST,
    execArgv: [],
  });
  function exchange(message: object): Promise<Record<string, unknown>> {
    return new Promise((resolve, reject) => {
      const timeout = setTimeout(() => reject(new Error("worker reply timeout")), 2_000);
      worker.once("message", (value: Record<string, unknown>) => {
        clearTimeout(timeout);
        resolve(value);
      });
      worker.postMessage(message);
    });
  }
  try {
    assert.equal((await exchange({ id: 1, kind: "neighbors", label: new String("A") })).ok, false);
    assert.equal((await exchange({ id: 2, kind: "neighborsWeighted", label: {} })).ok, false);
    assert.equal((await exchange({ id: 3, kind: "degree", label: 1 })).ok, false);
    assert.deepEqual((await exchange({ id: 4, kind: "addNode", label: "A", properties: {} })).value, 1);
    assert.deepEqual((await exchange({ id: 5, kind: "neighbors", label: "A" })).value, []);
    assert.equal((await exchange({ id: 0, kind: "close" })).ok, true);
  } finally {
    await worker.terminate();
  }
});
