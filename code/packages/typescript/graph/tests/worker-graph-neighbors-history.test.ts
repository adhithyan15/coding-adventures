import assert from "node:assert/strict";
import { test } from "node:test";
import { isDeepStrictEqual } from "node:util";
import { GraphRepr } from "../src/graph.js";
import { WorkerGraph } from "../src/worker-graph.js";
import type { WorkerGraphSnapshot } from "../src/worker-graph-wire.js";

type Kind = "remove" | "add" | "read" | "traverse" | "snapshot";
type Outcome = number | string[] | Array<[string, number]> | WorkerGraphSnapshot;
interface Call { kind: Kind; invocation: number; response: number; outcome: Outcome }

function permutations<T>(items: readonly T[]): T[][] {
  if (items.length === 0) return [[]];
  return items.flatMap((item, index) =>
    permutations([...items.slice(0, index), ...items.slice(index + 1)]).map((tail) => [item, ...tail]));
}

/** Pure three-node/edge model; no Graph methods or representation parity oracle. */
function admits(records: readonly Call[], repr: GraphRepr): boolean {
  return permutations(records).some((order) => {
    let ab = true;
    let ac = false;
    let revision = 2; // setup addEdge(A,B,0), addNode(C)
    for (let index = 0; index < order.length; index++) {
      const call = order[index];
      if (records.some((other) => other.response < call.invocation && order.indexOf(other) > index)) return false;
      if (call.kind === "remove") {
        if (!ab || call.outcome !== ++revision) return false;
        ab = false;
      } else if (call.kind === "add") {
        if (call.outcome !== ++revision) return false;
        ac = true;
      } else if (call.kind === "read") {
        const expected: Array<[string, number]> = [];
        if (ab) expected.push(["B", 0]);
        if (ac) expected.push(["C", 2]);
        if (!isDeepStrictEqual(call.outcome, expected)) return false;
      } else if (call.kind === "traverse") {
        const expected = ["A", ...(ab ? ["B"] : []), ...(ac ? ["C"] : [])];
        if (!isDeepStrictEqual(call.outcome, expected)) return false;
      } else {
        const edges: WorkerGraphSnapshot["edges"] = [];
        if (ab) edges.push({ left: "A", right: "B", weight: 0, properties: { weight: 0 } });
        if (ac) edges.push({ left: "A", right: "C", weight: 2, properties: { weight: 2 } });
        const expected: WorkerGraphSnapshot = {
          revision, repr, graphProperties: {},
          nodes: ["A", "B", "C"].map((label) => ({ label, properties: {} })),
          edges,
        };
        if (!isDeepStrictEqual(call.outcome, expected)) return false;
      }
    }
    return true;
  });
}

for (const repr of [GraphRepr.ADJACENCY_LIST, GraphRepr.ADJACENCY_MATRIX]) {
  test(`WorkerGraph ${repr}: 32 mixed adjacency/traversal write/read/snapshot histories`, async () => {
    const kinds: readonly Kind[] = ["remove", "add", "read", "traverse", "snapshot"];
    for (let seed = 0; seed < 32; seed++) {
      const owner = new WorkerGraph(repr);
      const records: Call[] = [];
      let clock = 0;
      try {
        assert.equal(await owner.addEdge("A", "B", 0), 1);
        assert.equal(await owner.addNode("C"), 2);
        const rotated = [...kinds.slice(seed % 5), ...kinds.slice(0, seed % 5)];
        await Promise.all(rotated.map((kind) => {
          const invocation = ++clock;
          const pending = kind === "remove" ? owner.removeEdge("A", "B")
            : kind === "add" ? owner.addEdge("A", "C", 2)
            : kind === "read" ? owner.neighborsWeighted("A")
            : kind === "traverse" ? owner.bfs("A")
            : owner.snapshot();
          return pending.then((outcome) => { records.push({ kind, invocation, response: ++clock, outcome }); });
        }));
        assert.equal(admits(records, repr), true, `seed ${seed}`);
        const badRevision = records.map((record) => record.kind === "remove"
          ? { ...record, outcome: 99 } : record);
        assert.equal(admits(badRevision, repr), false);
        const wrongTraversal = records.map((record) => record.kind === "traverse"
          ? { ...record, outcome: ["A", "C", "B"] } : record);
        assert.equal(admits(wrongTraversal, repr), false);
      } finally {
        await owner.close();
      }
    }
  });

  test(`WorkerGraph ${repr}: staggered adjacency precedence rejects stale and omitted-zero reads`, async () => {
    const owner = new WorkerGraph(repr);
    const records: Call[] = [];
    let clock = 0;
    try {
      await owner.addEdge("A", "B", 0);
      await owner.addNode("C");
      const removeInvocation = ++clock;
      const removed = await owner.removeEdge("A", "B");
      records.push({ kind: "remove", invocation: removeInvocation, response: ++clock, outcome: removed });
      const readInvocation = ++clock;
      const afterRemove = await owner.neighborsWeighted("A");
      records.push({ kind: "read", invocation: readInvocation, response: ++clock, outcome: afterRemove });
      const traversalInvocation = ++clock;
      const traversal = await owner.bfs("A");
      records.push({ kind: "traverse", invocation: traversalInvocation, response: ++clock, outcome: traversal });
      const snapshotInvocation = ++clock;
      const snapshot = await owner.snapshot();
      records.push({ kind: "snapshot", invocation: snapshotInvocation, response: ++clock, outcome: snapshot });
      assert.deepEqual(afterRemove, []);
      assert.deepEqual(traversal, ["A"]);
      assert.equal(admits(records, repr), true);
      const stale = records.map((record) => record.kind === "read"
        ? { ...record, outcome: [["B", 0]] as Array<[string, number]> } : record);
      assert.equal(admits(stale, repr), false);
      const staleTraversal = records.map((record) => record.kind === "traverse"
        ? { ...record, outcome: ["A", "B"] } : record);
      assert.equal(admits(staleTraversal, repr), false);
      assert.deepEqual(await owner.dfs("A"), ["A"]);
    } finally {
      await owner.close();
    }

    const zeroOwner = new WorkerGraph(repr);
    try {
      await zeroOwner.addEdge("A", "B", 0);
      await zeroOwner.addNode("C");
      const add = await zeroOwner.addEdge("A", "C", 2);
      const result = await zeroOwner.neighborsWeighted("A");
      assert.equal(add, 3);
      assert.deepEqual(result, [["B", 0], ["C", 2]]);
      const zeroRecords: Call[] = [
        { kind: "add", invocation: 1, response: 2, outcome: add },
        { kind: "read", invocation: 3, response: 4, outcome: result },
      ];
      assert.equal(admits(zeroRecords, repr), true);
      assert.equal(admits([{ ...zeroRecords[0] }, { ...zeroRecords[1], outcome: [["C", 2]] as Array<[string, number]> }], repr), false);
    } finally {
      await zeroOwner.close();
    }
  });
}
