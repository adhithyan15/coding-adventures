import assert from "node:assert/strict";
import { test } from "node:test";
import { Worker } from "node:worker_threads";
import { GraphRepr } from "../src/graph.js";
import { WorkerGraph } from "../src/worker-graph.js";

for (const repr of [GraphRepr.ADJACENCY_LIST, GraphRepr.ADJACENCY_MATRIX]) {
  test(`WorkerGraph ${repr}: detached property bags and canonical edge weight`, async () => {
    const owner = new WorkerGraph(repr);
    try {
      assert.deepEqual(await owner.graphProperties(), {});
      assert.equal(await owner.setGraphProperty("title", "map"), 1);
      assert.equal(await owner.removeGraphProperty("absent"), 2);
      const graphBag = await owner.graphProperties();
      graphBag.title = "caller edit";
      assert.deepEqual(await owner.graphProperties(), { title: "map" });
      assert.equal(await owner.addNode("A", { label: "first" }), 3);
      assert.equal(await owner.setNodeProperty("A", "active", true), 4);
      assert.equal(await owner.removeNodeProperty("A", "absent"), 5);
      const nodeBag = await owner.nodeProperties("A");
      nodeBag.active = false;
      assert.deepEqual(await owner.nodeProperties("A"), { label: "first", active: true });
      assert.equal(await owner.addEdge("A", "B", 0, { route: "road" }), 6);
      assert.equal(await owner.setEdgeProperty("B", "A", "lanes", 2), 7);
      assert.deepEqual(await owner.edgeProperties("A", "B"), { route: "road", weight: 0, lanes: 2 });
      assert.equal(await owner.setEdgeProperty("A", "B", "weight", 3), 8);
      assert.equal(await owner.edgeWeight("B", "A"), 3);
      assert.equal(await owner.removeEdgeProperty("B", "A", "weight"), 9);
      assert.equal(await owner.edgeWeight("A", "B"), 1);
      assert.equal(await owner.removeEdgeProperty("A", "B", "absent"), 10);
      const edgeBag = await owner.edgeProperties("B", "A");
      edgeBag.route = "caller edit";
      assert.deepEqual(await owner.edgeProperties("A", "B"), { route: "road", weight: 1, lanes: 2 });
      const snapshot = await owner.snapshot();
      assert.equal(snapshot.revision, 10);
      assert.deepEqual(snapshot.graphProperties, { title: "map" });
      assert.deepEqual(snapshot.edges[0].properties, { route: "road", weight: 1, lanes: 2 });
      assert.equal(await owner.removeNodeProperty("A", "active"), 11);
      assert.equal(await owner.removeEdgeProperty("A", "B", "lanes"), 12);
      assert.equal(await owner.removeGraphProperty("title"), 13);
      assert.deepEqual(await owner.graphProperties(), {});
      assert.deepEqual(await owner.nodeProperties("A"), { label: "first" });
      assert.deepEqual(await owner.edgeProperties("A", "B"), { route: "road", weight: 1 });
      assert.equal(snapshot.graphProperties.title, "map");
      assert.equal(snapshot.edges[0].properties.lanes, 2);
    } finally {
      await owner.close();
    }
  });

  test(`WorkerGraph ${repr}: invalid property operations preserve state`, async () => {
    const owner = new WorkerGraph(repr);
    const bad = owner as unknown as {
      setGraphProperty(key: unknown, value: unknown): Promise<number>;
      setNodeProperty(label: unknown, key: unknown, value: unknown): Promise<number>;
      setEdgeProperty(left: unknown, right: unknown, key: unknown, value: unknown): Promise<number>;
      removeEdgeProperty(left: unknown, right: unknown, key: unknown): Promise<number>;
    };
    try {
      await assert.rejects(owner.nodeProperties("missing"), /Node not found/);
      await assert.rejects(owner.edgeProperties("missing", "other"), /Edge not found/);
      await assert.rejects(owner.setNodeProperty("missing", "key", 1), /Node not found/);
      await assert.rejects(owner.removeNodeProperty("missing", "key"), /Node not found/);
      await assert.rejects(owner.setEdgeProperty("missing", "other", "key", 1), /Edge not found/);
      await assert.rejects(owner.removeEdgeProperty("missing", "other", "key"), /Edge not found/);
      for (const key of ["__proto__", "constructor", "prototype", new String("key")]) {
        await assert.rejects(bad.setGraphProperty(key, "x"), /key is unsupported/);
      }
      for (const value of [Number.NaN, Number.POSITIVE_INFINITY, {}, undefined, 1n, new Number(1)]) {
        await assert.rejects(bad.setGraphProperty("key", value), /finite scalars/);
      }
      await assert.rejects(bad.setNodeProperty("missing", "__proto__", "x"), /key is unsupported/);
      await assert.rejects(bad.setEdgeProperty("missing", "other", "weight", -1), /finite and nonnegative/);
      await assert.rejects(bad.setEdgeProperty("missing", "other", "weight", "x"), /finite and nonnegative/);
      await assert.rejects(bad.removeEdgeProperty("missing", "other", "__proto__"), /key is unsupported/);
      assert.equal((await owner.snapshot()).revision, 0);
      assert.deepEqual(await owner.graphProperties(), {});
      assert.equal(await owner.setGraphProperty("nullable", null), 1);
      assert.equal((await owner.graphProperties()).nullable, null);
    } finally {
      await owner.close();
    }
  });
}

test("WorkerGraph runner rejects malformed property messages and continues", async () => {
  const worker = new Worker(new URL("../src/worker-graph-runner.js", import.meta.url), {
    workerData: GraphRepr.ADJACENCY_LIST,
    execArgv: [],
  });
  let id = 0;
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
    assert.equal((await exchange({ id: ++id, kind: "setGraphProperty", key: "__proto__", value: "x" })).ok, false);
    assert.equal((await exchange({ id: ++id, kind: "setGraphProperty", key: "key", value: {} })).ok, false);
    assert.equal((await exchange({ id: ++id, kind: "setNodeProperty", label: {}, key: "key", value: 1 })).ok, false);
    assert.equal((await exchange({ id: ++id, kind: "setEdgeProperty", left: "A", right: "B", key: "weight", value: -1 })).ok, false);
    assert.equal((await exchange({ id: ++id, kind: "graphProperties" })).ok, true);
    assert.equal((await exchange({ id: ++id, kind: "setGraphProperty", key: "ok", value: true })).value, 1);
    assert.equal((await exchange({ id: ++id, kind: "removeGraphProperty", key: "absent" })).value, 2);
    assert.equal((await exchange({ id: 0, kind: "close" })).ok, true);
  } finally {
    await worker.terminate();
  }
});
