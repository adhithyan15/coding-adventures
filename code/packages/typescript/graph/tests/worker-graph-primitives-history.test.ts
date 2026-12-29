import assert from "node:assert/strict";
import { test } from "node:test";
import { isDeepStrictEqual } from "node:util";
import { GraphRepr } from "../src/graph.js";
import { WorkerGraph } from "../src/worker-graph.js";
import type { WorkerGraphSnapshot } from "../src/worker-graph-wire.js";

type Kind = "remove" | "read" | "add" | "snapshot";
interface Call {
  kind: Kind;
  invocation: number;
  response: number;
  outcome: number | boolean | WorkerGraphSnapshot;
}

function permutations<T>(items: readonly T[]): T[][] {
  if (items.length === 0) return [[]];
  return items.flatMap((item, index) =>
    permutations([...items.slice(0, index), ...items.slice(index + 1)]).map((tail) => [item, ...tail]));
}

/** The model stores only its own edge flag and value; it never calls Graph. */
function admits(records: readonly Call[], repr: GraphRepr): boolean {
  return permutations(records).some((order) => {
    let present = true;
    let weight = 2;
    let route = "initial";
    let revision = 1;
    for (let index = 0; index < order.length; index++) {
      const call = order[index];
      if (records.some((other) => other.response < call.invocation && order.indexOf(other) > index)) return false;
      if (call.kind === "remove") {
        if (!present || call.outcome !== ++revision) return false;
        present = false;
      } else if (call.kind === "add") {
        present = true;
        weight = 0;
        route = "later";
        if (call.outcome !== ++revision) return false;
      } else if (call.kind === "read") {
        if (call.outcome !== present) return false;
      } else {
        const expected: WorkerGraphSnapshot = {
          revision,
          repr,
          graphProperties: {},
          nodes: [{ label: "A", properties: {} }, { label: "B", properties: {} }],
          edges: present ? [{ left: "A", right: "B", weight, properties: { route, weight } }] : [],
        };
        if (!isDeepStrictEqual(call.outcome, expected)) return false;
      }
    }
    return true;
  });
}

for (const repr of [GraphRepr.ADJACENCY_LIST, GraphRepr.ADJACENCY_MATRIX]) {
  test(`WorkerGraph ${repr}: 32 mixed removal/read/add/snapshot histories`, async () => {
    const kinds: readonly Kind[] = ["remove", "read", "add", "snapshot"];
    for (let seed = 0; seed < 32; seed++) {
      const owner = new WorkerGraph(repr);
      const records: Call[] = [];
      let clock = 0;
      try {
        assert.equal(await owner.addEdge("A", "B", 2, { route: "initial" }), 1);
        const rotated = [...kinds.slice(seed % 4), ...kinds.slice(0, seed % 4)];
        await Promise.all(rotated.map((kind) => {
          const invocation = ++clock;
          const pending = kind === "remove" ? owner.removeEdge("B", "A")
            : kind === "read" ? owner.hasEdge("A", "B")
            : kind === "add" ? owner.addEdge("A", "B", 0, { route: "later" })
            : owner.snapshot();
          return pending.then((outcome) => {
            records.push({ kind, invocation, response: ++clock, outcome });
          });
        }));
        assert.equal(admits(records, repr), true, `seed ${seed}`);
        const skippedRemove = records.map((record) => record.kind === "remove"
          ? { ...record, outcome: 99 }
          : record);
        assert.equal(admits(skippedRemove, repr), false);
      } finally {
        await owner.close();
      }
    }
  });

  test(`WorkerGraph ${repr}: response-before-invocation removal precedence`, async () => {
    const owner = new WorkerGraph(repr);
    try {
      await owner.addEdge("A", "B", 0);
      const records: Call[] = [];
      let clock = 0;
      const removeInvocation = ++clock;
      const removed = await owner.removeEdge("B", "A");
      records.push({ kind: "remove", invocation: removeInvocation, response: ++clock, outcome: removed });
      const readInvocation = ++clock;
      const present = await owner.hasEdge("A", "B");
      records.push({ kind: "read", invocation: readInvocation, response: ++clock, outcome: present });
      const snapshotInvocation = ++clock;
      const snapshot = await owner.snapshot();
      records.push({ kind: "snapshot", invocation: snapshotInvocation, response: ++clock, outcome: snapshot });
      assert.equal(removed, 2);
      assert.equal(present, false);
      assert.equal(snapshot.revision, 2);
      assert.equal(admits(records, repr), true);
      // In-domain fabrications: a skipped deletion leaves the old edge in
      // the snapshot, or a read falsely reports it present after removal.
      const skipped = records.map((record) => record.kind === "snapshot"
        ? { ...record, outcome: {
            ...snapshot,
            edges: [{ left: "A", right: "B", weight: 0, properties: { weight: 0 } }],
          } }
        : record);
      assert.equal(admits(skipped, repr), false);
      const wrongRead = records.map((record) => record.kind === "read"
        ? { ...record, outcome: true }
        : record);
      assert.equal(admits(wrongRead, repr), false);
    } finally {
      await owner.close();
    }
  });
}
