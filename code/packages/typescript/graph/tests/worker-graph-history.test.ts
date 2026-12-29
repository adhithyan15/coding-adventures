import assert from "node:assert/strict";
import { test } from "node:test";
import { GraphRepr } from "../src/graph.js";
import { WorkerGraph } from "../src/worker-graph.js";
import type { WorkerGraphSnapshot } from "../src/worker-graph-wire.js";

interface RecordOfCall {
  label: string;
  invocation: number;
  response: number;
  revision: number;
}

function permutations<T>(items: readonly T[]): T[][] {
  if (items.length === 0) return [[]];
  return items.flatMap((item, index) =>
    permutations([...items.slice(0, index), ...items.slice(index + 1)]).map((tail) => [item, ...tail]));
}

/**
 * A separate serial model: each call adds a unique node. A candidate order
 * must honor response-before-invocation, the worker revision, and the final
 * ordered snapshot. The checker has no access to Graph's mutation logic.
 */
function admitsSerialOrder(records: readonly RecordOfCall[], snapshot: WorkerGraphSnapshot): boolean {
  return permutations(records).some((order) =>
    order.every((call, index) => call.revision === index + 1) &&
    order.every((call, index) => records.every((other) =>
      !(other.response < call.invocation) || order.indexOf(other) < index)) &&
    snapshot.revision === order.length &&
    snapshot.edges.length === 0 &&
    snapshot.nodes.map((node) => node.label).join("|") === order.map((call) => call.label).join("|"));
}

for (const repr of [GraphRepr.ADJACENCY_LIST, GraphRepr.ADJACENCY_MATRIX]) {
  test(`WorkerGraph ${repr}: 64 four-caller overlapping histories and impossible controls`, async () => {
    for (let seed = 0; seed < 64; seed++) {
      const owner = new WorkerGraph(repr);
      let clock = 0;
      const records: RecordOfCall[] = [];
      try {
        // Post all four requests before awaiting any response. Their invocations
        // overlap on this event loop while the actual owner is another thread.
        const calls = [0, 1, 2, 3].map((index) => {
          const label = `${seed}:${index}`;
          const invocation = ++clock;
          return owner.addNode(label).then((revision) => {
            records.push({ label, invocation, response: ++clock, revision });
          });
        });
        await Promise.all(calls);
        const snapshot = await owner.snapshot();
        assert.equal(admitsSerialOrder(records, snapshot), true, `seed ${seed}`);
        // Executed controls: a skipped write, duplicate revision, and a
        // fabricated real-time ordering contradictory to the revision.
        assert.equal(admitsSerialOrder(records, { ...snapshot, nodes: snapshot.nodes.slice(1) }), false);
        const byRevision = [...records].sort((a, b) => a.revision - b.revision);
        assert.equal(admitsSerialOrder(records.map((record) => ({
          ...record, revision: record === byRevision[0] ? 2 : record.revision,
        })), snapshot), false);
        const impossible = records.map((record) => record === byRevision[0]
          ? { ...record, invocation: byRevision[1].response + 1 }
          : record);
        assert.equal(admitsSerialOrder(impossible, snapshot), false);
      } finally {
        await owner.close();
      }
    }
  });

  test(`WorkerGraph ${repr}: distinct response-before-invocation schedule`, async () => {
    const owner = new WorkerGraph(repr);
    try {
      const firstRevision = await owner.addNode("first");
      const firstResponse = 2;
      const secondInvocation = 3;
      const secondRevision = await owner.addNode("second");
      const snapshot = await owner.snapshot();
      assert.ok(firstResponse < secondInvocation);
      assert.ok(firstRevision < secondRevision);
      assert.equal(admitsSerialOrder([
        { label: "first", invocation: 1, response: firstResponse, revision: firstRevision },
        { label: "second", invocation: secondInvocation, response: 4, revision: secondRevision },
      ], snapshot), true);
    } finally {
      await owner.close();
    }
  });
}
