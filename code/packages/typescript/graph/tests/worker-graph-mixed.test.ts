import assert from "node:assert/strict";
import { test } from "node:test";
import { isDeepStrictEqual } from "node:util";
import { GraphRepr } from "../src/graph.js";
import { WorkerGraph } from "../src/worker-graph.js";
import type { WorkerGraphSnapshot } from "../src/worker-graph-wire.js";

type Kind = "A" | "edge" | "snapshot" | "C";
interface Call {
  kind: Kind;
  invocation: number;
  response: number;
  outcome: number | WorkerGraphSnapshot;
}

function permutations<T>(items: readonly T[]): T[][] {
  if (items.length === 0) return [[]];
  return items.flatMap((item, index) =>
    permutations([...items.slice(0, index), ...items.slice(index + 1)]).map((tail) => [item, ...tail]));
}

/** Replay each candidate on an independent ordered-array/nested-record model. */
function admitsMixedOrder(records: readonly Call[], repr: GraphRepr): boolean {
  return permutations(records).some((order) => {
    const nodes = new Map<string, Record<string, string>>();
    let hasEdge = false;
    let revision = 0;
    for (let index = 0; index < order.length; index++) {
      const call = order[index];
      if (records.some((other) => other.response < call.invocation && order.indexOf(other) > index)) return false;
      if (call.kind === "A" || call.kind === "C") {
        nodes.set(call.kind, { ...(nodes.get(call.kind) ?? {}), flag: call.kind.toLowerCase() });
        if (call.outcome !== ++revision) return false;
      } else if (call.kind === "edge") {
        if (!nodes.has("A")) nodes.set("A", {});
        if (!nodes.has("B")) nodes.set("B", {});
        hasEdge = true;
        if (call.outcome !== ++revision) return false;
      } else {
        const expected: WorkerGraphSnapshot = {
          revision,
          repr,
          graphProperties: {},
          nodes: [...nodes].map(([label, properties]) => ({ label, properties: { ...properties } })),
          edges: hasEdge ? [{ left: "A", right: "B", weight: 2, properties: { route: "x", weight: 2 } }] : [],
        };
        if (!isDeepStrictEqual(call.outcome, expected)) return false;
      }
    }
    return true;
  });
}

for (const repr of [GraphRepr.ADJACENCY_LIST, GraphRepr.ADJACENCY_MATRIX]) {
  test(`WorkerGraph ${repr}: 32 mixed write/snapshot worker histories`, async () => {
    const kinds: readonly Kind[] = ["A", "edge", "snapshot", "C"];
    for (let seed = 0; seed < 32; seed++) {
      const owner = new WorkerGraph(repr);
      const records: Call[] = [];
      let clock = 0;
      try {
        const rotated = [...kinds.slice(seed % 4), ...kinds.slice(0, seed % 4)];
        const calls = rotated.map((kind) => {
          const invocation = ++clock;
          const pending = kind === "A" ? owner.addNode("A", { flag: "a" })
            : kind === "C" ? owner.addNode("C", { flag: "c" })
            : kind === "edge" ? owner.addEdge("A", "B", 2, { route: "x" })
            : owner.snapshot();
          return pending.then((outcome) => {
            records.push({ kind, invocation, response: ++clock, outcome });
          });
        });
        await Promise.all(calls);
        assert.equal(admitsMixedOrder(records, repr), true, `mixed seed ${seed}`);
        const poisoned = records.map((record) => record.kind === "snapshot"
          ? { ...record, outcome: { ...(record.outcome as WorkerGraphSnapshot), revision: 99 } }
          : record);
        assert.equal(admitsMixedOrder(poisoned, repr), false);
        assert.deepEqual((await owner.snapshot()).nodes.map((node) => node.label).sort(), ["A", "B", "C"]);
      } finally {
        await owner.close();
      }
    }
  });
}
