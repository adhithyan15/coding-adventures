import assert from "node:assert/strict";
import { test } from "node:test";
import { Worker } from "node:worker_threads";
import { bfs, dfs } from "../src/algorithms.js";
import { Graph, GraphRepr } from "../src/graph.js";
import { WorkerGraph } from "../src/worker-graph.js";

for (const repr of [GraphRepr.ADJACENCY_LIST, GraphRepr.ADJACENCY_MATRIX]) {
  test(`WorkerGraph ${repr}: detached BFS/DFS and ordinary parity`, async () => {
    const owner = new WorkerGraph(repr);
    const ordinary = new Graph<string>(repr);
    try {
      for (const label of ["A", "C", "B", "isolated", "nul\0label"]) {
        await owner.addNode(label);
        ordinary.addNode(label);
      }
      for (const [left, right, weight] of [
        ["A", "C", 0], ["A", "B", 2], ["C", "nul\0label", 1],
        ["B", "nul\0label", 3], ["C", "C", 0],
      ] as const) {
        await owner.addEdge(left, right, weight);
        ordinary.addEdge(left, right, weight);
      }
      assert.deepEqual(await owner.bfs("A"), bfs(ordinary, "A"));
      assert.deepEqual(await owner.dfs("A"), dfs(ordinary, "A"));
      assert.deepEqual(await owner.bfs("isolated"), ["isolated"]);
      const first = await owner.bfs("A");
      first[0] = "caller edit";
      first.push("extra");
      assert.deepEqual(await owner.bfs("A"), bfs(ordinary, "A"));
      const second = await owner.dfs("A");
      second.reverse();
      assert.deepEqual(await owner.dfs("A"), dfs(ordinary, "A"));
      const before = (await owner.snapshot()).revision;
      await assert.rejects(owner.bfs("missing"), /Node not found: missing/);
      await assert.rejects(owner.dfs("missing"), /Node not found: missing/);
      const bad = owner as unknown as { bfs(value: unknown): Promise<string[]>; dfs(value: unknown): Promise<string[]> };
      await assert.rejects(bad.bfs(new String("A")), /primitive strings/);
      await assert.rejects(bad.dfs({ label: "A" }), /primitive strings/);
      assert.equal((await owner.snapshot()).revision, before);
      await owner.removeEdge("A", "B");
      ordinary.removeEdge("A", "B");
      await owner.addEdge("B", "A", 2);
      ordinary.addEdge("B", "A", 2);
      assert.deepEqual(await owner.bfs("A"), bfs(ordinary, "A"));
      assert.deepEqual(await owner.dfs("A"), dfs(ordinary, "A"));
    } finally {
      await owner.close();
    }
    await assert.rejects(owner.bfs("A"), /closed/);
    await assert.rejects(owner.dfs("A"), /closed/);
  });

  test(`WorkerGraph ${repr}: collation tie keeps representation order`, async () => {
    const owner = new WorkerGraph(repr);
    const ordinary = new Graph<string>(repr);
    const composed = "é";
    const decomposed = "e\u0301";
    assert.notEqual(composed, decomposed);
    assert.equal(composed.localeCompare(decomposed), 0);
    try {
      for (const label of ["root", composed, decomposed]) {
        await owner.addNode(label);
        ordinary.addNode(label);
      }
      await owner.addEdge("root", decomposed);
      ordinary.addEdge("root", decomposed);
      await owner.addEdge("root", composed);
      ordinary.addEdge("root", composed);
      assert.deepEqual(await owner.bfs("root"), bfs(ordinary, "root"));
      assert.deepEqual(await owner.dfs("root"), dfs(ordinary, "root"));
      assert.deepEqual(await owner.bfs("root"), repr === GraphRepr.ADJACENCY_LIST
        ? ["root", decomposed, composed] : ["root", composed, decomposed]);
    } finally {
      await owner.close();
    }
  });
}

test("WorkerGraph runner rejects boxed traversal labels and continues", async () => {
  const worker = new Worker(new URL("../src/worker-graph-runner.js", import.meta.url), {
    workerData: GraphRepr.ADJACENCY_LIST, execArgv: [],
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
    assert.equal((await exchange({ id: 1, kind: "bfs", label: new String("A") })).ok, false);
    assert.equal((await exchange({ id: 2, kind: "dfs", label: {} })).ok, false);
    assert.equal((await exchange({ id: 3, kind: "addNode", label: "A", properties: {} })).value, 1);
    assert.deepEqual((await exchange({ id: 4, kind: "bfs", label: "A" })).value, ["A"]);
    assert.deepEqual((await exchange({ id: 5, kind: "dfs", label: "A" })).value, ["A"]);
    assert.equal((await exchange({ id: 0, kind: "close" })).ok, true);
  } finally {
    await worker.terminate();
  }
});
