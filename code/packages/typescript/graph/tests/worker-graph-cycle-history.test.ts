import assert from "node:assert/strict";
import { test } from "node:test";
import { isDeepStrictEqual } from "node:util";
import { GraphRepr } from "../src/graph.js";
import { WorkerGraph } from "../src/worker-graph.js";
import type { WorkerGraphSnapshot } from "../src/worker-graph-wire.js";

type Kind = "add" | "remove" | "cycle" | "snapshot";
type Outcome = number | boolean | WorkerGraphSnapshot;
interface Call { kind: Kind; invocation: number; response: number; outcome: Outcome }

function permutations<T>(items: readonly T[]): T[][] {
  if (items.length === 0) return [[]];
  return items.flatMap((item, index) =>
    permutations([...items.slice(0, index), ...items.slice(index + 1)]).map((tail) => [item, ...tail]));
}

/** Pure structural three-edge model; no Graph calls or snapshots drive it. */
function admits(records: readonly Call[], repr: GraphRepr): boolean {
  return permutations(records).some((order) => {
    let ab = true;
    const ac = true;
    let bc = false;
    let revision = 2; // setup addEdge(A,B,0), addEdge(A,C,1)
    for (let index = 0; index < order.length; index++) {
      const call = order[index];
      if (records.some((other) => other.response < call.invocation && order.indexOf(other) > index)) return false;
      if (call.kind === "add") {
        if (call.outcome !== ++revision) return false;
        bc = true;
      } else if (call.kind === "remove") {
        if (!ab || call.outcome !== ++revision) return false;
        ab = false;
      } else if (call.kind === "cycle") {
        if (call.outcome !== (ab && ac && bc)) return false;
      } else {
        const edges: WorkerGraphSnapshot["edges"] = [];
        if (ab) edges.push({ left: "A", right: "B", weight: 0, properties: { weight: 0 } });
        if (ac) edges.push({ left: "A", right: "C", weight: 1, properties: { weight: 1 } });
        if (bc) edges.push({ left: "B", right: "C", weight: 2, properties: { weight: 2 } });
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
  test(`WorkerGraph ${repr}: 32 mixed cycle write/read/snapshot histories`, async () => {
    const kinds: readonly Kind[] = ["add", "remove", "cycle", "snapshot"];
    for (let seed = 0; seed < 32; seed++) {
      const owner = new WorkerGraph(repr);
      const records: Call[] = [];
      let clock = 0;
      try {
        assert.equal(await owner.addEdge("A", "B", 0), 1);
        assert.equal(await owner.addEdge("A", "C", 1), 2);
        const rotated = [...kinds.slice(seed % 4), ...kinds.slice(0, seed % 4)];
        await Promise.all(rotated.map((kind) => {
          const invocation = ++clock;
          const pending = kind === "add" ? owner.addEdge("B", "C", 2)
            : kind === "remove" ? owner.removeEdge("A", "B")
            : kind === "cycle" ? owner.hasCycle()
            : owner.snapshot();
          return pending.then((outcome) => { records.push({ kind, invocation, response: ++clock, outcome }); });
        }));
        assert.equal(admits(records, repr), true, `seed ${seed}`);
        const badRevision = records.map((record) => record.kind === "remove"
          ? { ...record, outcome: 99 } : record);
        assert.equal(admits(badRevision, repr), false);
      } finally {
        await owner.close();
      }
    }
  });

  test(`WorkerGraph ${repr}: completed cycle break rejects stale true`, async () => {
    const owner = new WorkerGraph(repr);
    const records: Call[] = [];
    let clock = 0;
    try {
      await owner.addEdge("A", "B", 0);
      await owner.addEdge("A", "C", 1);
      const addInvocation = ++clock;
      const added = await owner.addEdge("B", "C", 2);
      records.push({ kind: "add", invocation: addInvocation, response: ++clock, outcome: added });
      const cycleInvocation = ++clock;
      const beforeBreak = await owner.hasCycle();
      records.push({ kind: "cycle", invocation: cycleInvocation, response: ++clock, outcome: beforeBreak });
      assert.equal(beforeBreak, true);
      const omittedCycle = records.map((record) => record.kind === "cycle"
        ? { ...record, outcome: false } : record);
      assert.equal(admits(omittedCycle, repr), false);
      const removeInvocation = ++clock;
      const removed = await owner.removeEdge("A", "B");
      records.push({ kind: "remove", invocation: removeInvocation, response: ++clock, outcome: removed });
      const afterInvocation = ++clock;
      const afterBreak = await owner.hasCycle();
      records.push({ kind: "cycle", invocation: afterInvocation, response: ++clock, outcome: afterBreak });
      assert.equal(afterBreak, false);
      assert.equal(admits(records, repr), true);
      const stale = records.map((record) => record.kind === "cycle" && record.invocation === afterInvocation
        ? { ...record, outcome: true } : record);
      assert.equal(admits(stale, repr), false);
    } finally {
      await owner.close();
    }
  });
}
