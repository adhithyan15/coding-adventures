import assert from "node:assert/strict";
import { test } from "node:test";
import { isDeepStrictEqual } from "node:util";
import { GraphRepr } from "../src/graph.js";
import { WorkerGraph } from "../src/worker-graph.js";
import type { WorkerGraphSnapshot } from "../src/worker-graph-wire.js";

type Kind = "weight" | "remove" | "path" | "snapshot";
type Outcome = number | string[] | WorkerGraphSnapshot;
interface Call { kind: Kind; invocation: number; response: number; outcome: Outcome }

function permutations<T>(items: readonly T[]): T[][] {
  if (items.length === 0) return [[]];
  return items.flatMap((item, index) =>
    permutations([...items.slice(0, index), ...items.slice(index + 1)]).map((tail) => [item, ...tail]));
}

/** Independent fixed three-edge state machine. Unique shortest routes make
 * path comparison independent of ordinary algorithm tie choices. */
function admits(records: readonly Call[], repr: GraphRepr): boolean {
  return permutations(records).some((order) => {
    let ab = 1;
    let ac = 4;
    const bc = 1;
    let revision = 3;
    for (let index = 0; index < order.length; index++) {
      const call = order[index];
      if (records.some((other) => other.response < call.invocation && order.indexOf(other) > index)) return false;
      if (call.kind === "weight") {
        ab = 9;
        if (call.outcome !== ++revision) return false;
      } else if (call.kind === "remove") {
        if (ac < 0 || call.outcome !== ++revision) return false;
        ac = -1;
      } else if (call.kind === "path") {
        const viaB = ab + bc;
        const expected = ac >= 0 && ac < viaB ? ["A", "C"] : ["A", "B", "C"];
        if (!isDeepStrictEqual(call.outcome, expected)) return false;
      } else {
        const edges: WorkerGraphSnapshot["edges"] = [
          { left: "B", right: "C", weight: bc, properties: { weight: bc } },
          { left: "A", right: "B", weight: ab, properties: { weight: ab } },
        ];
        if (ac >= 0) edges.push({ left: "A", right: "C", weight: ac, properties: { weight: ac } });
        edges.sort((a, b) => a.weight - b.weight || a.left.localeCompare(b.left) || a.right.localeCompare(b.right));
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
  test(`WorkerGraph ${repr}: 32 mixed weight/remove/path/snapshot histories`, async () => {
    const kinds: readonly Kind[] = ["weight", "remove", "path", "snapshot"];
    for (let seed = 0; seed < 32; seed++) {
      const owner = new WorkerGraph(repr);
      const records: Call[] = [];
      let clock = 0;
      try {
        assert.equal(await owner.addEdge("A", "B", 1), 1);
        assert.equal(await owner.addEdge("B", "C", 1), 2);
        assert.equal(await owner.addEdge("A", "C", 4), 3);
        const rotated = [...kinds.slice(seed % 4), ...kinds.slice(0, seed % 4)];
        await Promise.all(rotated.map((kind) => {
          const invocation = ++clock;
          const pending = kind === "weight" ? owner.setEdgeProperty("A", "B", "weight", 9)
            : kind === "remove" ? owner.removeEdge("A", "C")
            : kind === "path" ? owner.shortestPath("A", "C")
            : owner.snapshot();
          return pending.then((outcome) => { records.push({ kind, invocation, response: ++clock, outcome }); });
        }));
        assert.equal(admits(records, repr), true, `seed ${seed}`);
        const badRevision = records.map((record) => record.kind === "weight"
          ? { ...record, outcome: 99 } : record);
        assert.equal(admits(badRevision, repr), false);
      } finally {
        await owner.close();
      }
    }
  });

  test(`WorkerGraph ${repr}: completed weight write excludes stale shortest path`, async () => {
    const owner = new WorkerGraph(repr);
    const records: Call[] = [];
    let clock = 0;
    try {
      await owner.addEdge("A", "B", 1);
      await owner.addEdge("B", "C", 1);
      await owner.addEdge("A", "C", 4);
      const before = await owner.shortestPath("A", "C");
      assert.deepEqual(before, ["A", "B", "C"]);
      const invocation = ++clock;
      const revision = await owner.setEdgeProperty("A", "B", "weight", 9);
      records.push({ kind: "weight", invocation, response: ++clock, outcome: revision });
      const readInvocation = ++clock;
      const after = await owner.shortestPath("A", "C");
      records.push({ kind: "path", invocation: readInvocation, response: ++clock, outcome: after });
      assert.deepEqual(after, ["A", "C"]);
      assert.equal(admits(records, repr), true);
      const stale = records.map((record) => record.kind === "path"
        ? { ...record, outcome: before } : record);
      assert.equal(admits(stale, repr), false);
      const omitted = records.map((record) => record.kind === "weight"
        ? { ...record, outcome: 3 } : record);
      assert.equal(admits(omitted, repr), false);
    } finally {
      await owner.close();
    }
  });
}
