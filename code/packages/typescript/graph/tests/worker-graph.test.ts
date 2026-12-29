import assert from "node:assert/strict";
import { test } from "node:test";
import { threadId, Worker } from "node:worker_threads";
import { GraphRepr } from "../src/graph.js";
import { WorkerGraph } from "../src/worker-graph.js";
import { copyPropertyBag, nextSafeInteger } from "../src/worker-graph-wire.js";

for (const repr of [GraphRepr.ADJACENCY_LIST, GraphRepr.ADJACENCY_MATRIX]) {
  test(`WorkerGraph ${repr}: detached snapshot, zero weight, and real worker`, async () => {
    const owner = new WorkerGraph(repr);
    try {
      assert.equal(await owner.addNode("A", { kind: "start" }), 1);
      assert.equal(await owner.addEdge("A", "A", 0, { tag: "loop" }), 2);
      const first = await owner.snapshot();
      assert.equal(first.revision, 2);
      assert.deepEqual(first.nodes.map((node) => node.label), ["A"]);
      assert.deepEqual(first.edges, [{ left: "A", right: "A", weight: 0, properties: { tag: "loop", weight: 0 } }]);
      first.nodes[0].properties.kind = "caller edit";
      first.edges[0].properties.tag = "caller edit";
      assert.equal((await owner.snapshot()).nodes[0].properties.kind, "start");
      assert.equal((await owner.snapshot()).edges[0].properties.tag, "loop");
      const worker = (owner as unknown as { worker: Worker }).worker;
      assert.ok(worker.threadId > 0 && worker.threadId !== threadId);
    } finally {
      await owner.close();
      await owner.close();
    }
    await assert.rejects(owner.snapshot(), /closed/);
  });

  test(`WorkerGraph ${repr}: delete, query, reverse edge, and re-add order`, async () => {
    const owner = new WorkerGraph(repr);
    try {
      assert.equal(await owner.hasNode("A"), false);
      assert.equal(await owner.hasEdge("A", "B"), false);
      await assert.rejects(owner.edgeWeight("A", "B"), /Edge not found/);
      await assert.rejects(owner.removeNode("A"), /Node not found/);
      await assert.rejects(owner.removeEdge("A", "B"), /Edge not found/);
      assert.equal((await owner.snapshot()).revision, 0);

      assert.equal(await owner.addNode("A", { saved: "yes" }), 1);
      assert.equal(await owner.addNode("B", { other: true }), 2);
      assert.equal(await owner.addEdge("B", "A", 0, { route: "zero" }), 3);
      assert.equal(await owner.addEdge("A", "A", 2, { loop: true }), 4);
      assert.equal(await owner.hasEdge("A", "B"), true);
      assert.equal(await owner.hasEdge("B", "A"), true);
      assert.equal(await owner.edgeWeight("A", "B"), 0);
      assert.equal(await owner.edgeWeight("B", "A"), 0);
      assert.equal((await owner.snapshot()).revision, 4);

      assert.equal(await owner.removeEdge("A", "B"), 5);
      assert.equal(await owner.hasEdge("B", "A"), false);
      await assert.rejects(owner.removeEdge("B", "A"), /Edge not found/);
      assert.equal((await owner.snapshot()).revision, 5);
      assert.equal(await owner.removeNode("A"), 6);
      assert.equal(await owner.hasNode("A"), false);
      assert.equal(await owner.hasEdge("A", "A"), false);
      assert.deepEqual((await owner.snapshot()).nodes.map((node) => node.label), ["B"]);
      assert.equal(await owner.addNode("A"), 7);
      const again = await owner.snapshot();
      assert.deepEqual(again.nodes.map((node) => node.label), ["B", "A"]);
      assert.equal(again.nodes[0].properties.other, true);
      assert.deepEqual(again.edges, []);
    } finally {
      await owner.close();
    }
  });
}

test("WorkerGraph primitive validation precedes posting and safe-revision guard precedes deletion", async () => {
  const owner = new WorkerGraph();
  const bad = owner as unknown as {
    removeNode(label: unknown): Promise<number>;
    removeEdge(left: unknown, right: unknown): Promise<number>;
    hasNode(label: unknown): Promise<boolean>;
    hasEdge(left: unknown, right: unknown): Promise<boolean>;
    edgeWeight(left: unknown, right: unknown): Promise<number>;
  };
  try {
    await assert.rejects(bad.removeNode({ label: "A" }), /primitive strings/);
    await assert.rejects(bad.removeEdge("A", new String("B")), /primitive strings/);
    await assert.rejects(bad.hasNode(1), /primitive strings/);
    await assert.rejects(bad.hasEdge("A", 1), /primitive strings/);
    await assert.rejects(bad.edgeWeight(null, "B"), /primitive strings/);
    assert.equal((await owner.snapshot()).revision, 0);
    // The runner guards the next revision before calling Graph.removeNode or
    // Graph.removeEdge. At exhaustion that error precedes even a missing
    // deletion target, preserving the unchanged graph state.
    assert.throws(() => nextSafeInteger(Number.MAX_SAFE_INTEGER, "revision"), /revision exhausted/);
  } finally {
    await owner.close();
  }
});

test("WorkerGraph rejects unsupported ingress before a worker mutation", async () => {
  const owner = new WorkerGraph();
  const bad = owner as unknown as { addNode(label: unknown, bag?: unknown): Promise<number> };
  try {
    await assert.rejects(bad.addNode({ id: "A" }), /primitive strings/);
    await assert.rejects(bad.addNode(new String("A")), /primitive strings/);
    await assert.rejects(owner.addEdge("A", "B", Number.NaN), /finite and nonnegative/);
    await assert.rejects(owner.addEdge("A", "B", -1), /finite and nonnegative/);
    await assert.rejects(bad.addNode("A", { nested: {} }), /finite scalars/);
    await assert.rejects(bad.addNode("A", { value: Number.POSITIVE_INFINITY }), /finite scalars/);
    await assert.rejects(bad.addNode("A", []), /plain record/);
    await assert.rejects(bad.addNode("A", null), /plain record/);
    const accessor = Object.defineProperty({}, "item", { enumerable: true, get: () => 1 });
    await assert.rejects(bad.addNode("A", accessor), /data fields/);
    const unsafe = Object.defineProperty({}, "__proto__", { enumerable: true, value: "x" });
    await assert.rejects(bad.addNode("A", unsafe), /unsupported/);
    await assert.rejects(bad.addNode("A", { [Symbol("x")]: "x" }), /unsupported/);
    const nullProto = Object.assign(Object.create(null) as Record<string, string>, { ok: "yes" });
    assert.equal(await owner.addNode("A", nullProto), 1);
    const bag = { ok: "before" };
    const posted = owner.addNode("B", bag);
    bag.ok = "after";
    await posted;
    assert.equal((await owner.snapshot()).nodes[1].properties.ok, "before");
    assert.deepEqual((await owner.snapshot()).nodes.map((node) => node.label), ["A", "B"]);
  } finally {
    await owner.close();
  }
});

test("WorkerGraph rejects inherited enumerable fields and bounds safe integers", async () => {
  const polluted = Object.prototype as Record<string, unknown>;
  Object.defineProperty(polluted, "inheritedWorkerGraphTest", { configurable: true, enumerable: true, value: "bad" });
  try {
    assert.throws(() => copyPropertyBag({}), /inherit enumerable/);
  } finally {
    delete polluted.inheritedWorkerGraphTest;
  }
  assert.throws(() => nextSafeInteger(Number.MAX_SAFE_INTEGER, "revision"), /exhausted/);
  assert.throws(() => new WorkerGraph("invalid" as GraphRepr), /representation is invalid/);
  assert.throws(() => copyPropertyBag(new Date()), /plain record/);
  assert.throws(() => copyPropertyBag(Object.defineProperty({}, "hidden", { value: 1 })), /data fields/);
  assert.deepEqual({ ...copyPropertyBag({ answer: true, note: null }) }, { answer: true, note: null });
  const owner = new WorkerGraph();
  try {
    (owner as unknown as { nextId: number }).nextId = Number.MAX_SAFE_INTEGER;
    await assert.rejects(owner.addNode("A"), /request ID exhausted/);
    await assert.rejects(owner.snapshot(), /request ID exhausted/);
  } finally {
    await owner.close(); // reserved close ID works after exhaustion
  }
});

test("close drains already-posted writes and rejects later requests", async () => {
  const owner = new WorkerGraph();
  const first = owner.addNode("A");
  const second = owner.addEdge("A", "B", 2);
  const closing = owner.close();
  assert.equal(await first, 1);
  assert.equal(await second, 2);
  await closing;
  await assert.rejects(owner.addNode("C"), /closed/);
  await owner.close();
});

test("an unexpected worker exit rejects future work and close still resolves", async () => {
  const owner = new WorkerGraph();
  const worker = (owner as unknown as { worker: Worker }).worker;
  await worker.terminate();
  await assert.rejects(owner.snapshot(), /closed/);
  await owner.close();
  await owner.close();
});

test("a posting failure removes its request without leaving a pending Promise", async () => {
  const owner = new WorkerGraph();
  const worker = (owner as unknown as { worker: Worker }).worker;
  const original = worker.postMessage.bind(worker);
  try {
    worker.postMessage = (() => { throw new Error("synthetic post failure"); }) as typeof worker.postMessage;
    await assert.rejects(owner.addNode("A"), /synthetic post failure/);
    assert.equal((owner as unknown as { pending: Map<number, unknown> }).pending.size, 0);
  } finally {
    worker.postMessage = original;
    await owner.close();
  }
});

test("unknown reply ID rejects a matched in-flight request via fail-all", async () => {
  const owner = new WorkerGraph();
  const pending = owner.addNode("A");
  const worker = (owner as unknown as { worker: Worker }).worker;
  worker.emit("message", { id: 999, ok: true, value: 1 });
  await assert.rejects(pending, /unknown/);
  await owner.close();
});

test("malformed matched reply rejects its pending Promise and failed close is idempotent", async () => {
  const owner = new WorkerGraph();
  const pending = owner.addNode("A");
  const worker = (owner as unknown as { worker: Worker }).worker;
  worker.emit("message", { id: 1, ok: true });
  await assert.rejects(pending, /malformed/);
  await assert.rejects(owner.snapshot(), /closed/);
  await owner.close();
  await owner.close();
});

test("worker validates malformed wire input and continues processing", async () => {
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
    assert.equal((await exchange({ id: ++id, kind: "addNode", label: {}, properties: {} })).ok, false);
    assert.equal((await exchange({ id: ++id, kind: "addEdge", left: "A", right: "B", weight: -1, properties: {} })).ok, false);
    assert.equal((await exchange({ id: ++id, kind: "addNode", label: "A", properties: { bad: {} } })).ok, false);
    assert.equal((await exchange({ id: ++id, kind: "bogus" })).ok, false);
    assert.equal((await exchange({ id: ++id, kind: "addNode", label: "A", properties: {} })).value, 1);
    assert.equal((await exchange({ id: ++id, kind: "removeNode", label: {} })).ok, false);
    assert.equal((await exchange({ id: ++id, kind: "hasNode", label: "A" })).value, true);
    assert.equal((await exchange({ id: ++id, kind: "hasEdge", left: "A", right: "B" })).value, false);
    assert.equal((await exchange({ id: ++id, kind: "edgeWeight", left: "A", right: "B" })).ok, false);
    assert.equal((await exchange({ id: ++id, kind: "removeEdge", left: "A", right: "B" })).ok, false);
    assert.equal((await exchange({ id: ++id, kind: "removeNode", label: "A" })).value, 2);
    assert.equal((await exchange({ id: ++id, kind: "snapshot" })).ok, true);
    assert.equal((await exchange({ id: 0, kind: "close" })).ok, true);
  } finally {
    await worker.terminate();
  }
});
