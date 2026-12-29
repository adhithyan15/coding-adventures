import assert from "node:assert/strict";
import { test } from "node:test";
import { isDeepStrictEqual } from "node:util";
import { GraphRepr, type GraphPropertyBag } from "../src/graph.js";
import { WorkerGraph } from "../src/worker-graph.js";
import type { WorkerGraphSnapshot } from "../src/worker-graph-wire.js";

type Kind = "graphWrite" | "graphRead" | "nodeWrite" | "snapshot";
interface Call {
  kind: Kind;
  invocation: number;
  response: number;
  outcome: number | GraphPropertyBag | WorkerGraphSnapshot;
}

function permutations<T>(items: readonly T[]): T[][] {
  if (items.length === 0) return [[]];
  return items.flatMap((item, index) =>
    permutations([...items.slice(0, index), ...items.slice(index + 1)]).map((tail) => [item, ...tail]));
}

/** Pure record model: no Graph instance or worker methods calculate expected values. */
function admits(records: readonly Call[], repr: GraphRepr): boolean {
  return permutations(records).some((order) => {
    const graphProperties: GraphPropertyBag = {};
    const nodeProperties: GraphPropertyBag = {};
    let revision = 1; // one setup addNode("A") succeeded before all recorded calls
    for (let index = 0; index < order.length; index++) {
      const call = order[index];
      if (records.some((other) => other.response < call.invocation && order.indexOf(other) > index)) return false;
      if (call.kind === "graphWrite") {
        graphProperties.flag = true;
        if (call.outcome !== ++revision) return false;
      } else if (call.kind === "nodeWrite") {
        nodeProperties.mark = "x";
        if (call.outcome !== ++revision) return false;
      } else if (call.kind === "graphRead") {
        if (!isDeepStrictEqual(call.outcome, graphProperties)) return false;
      } else {
        const expected: WorkerGraphSnapshot = {
          revision,
          repr,
          graphProperties: { ...graphProperties },
          nodes: [{ label: "A", properties: { ...nodeProperties } }],
          edges: [],
        };
        if (!isDeepStrictEqual(call.outcome, expected)) return false;
      }
    }
    return true;
  });
}

for (const repr of [GraphRepr.ADJACENCY_LIST, GraphRepr.ADJACENCY_MATRIX]) {
  test(`WorkerGraph ${repr}: 32 mixed property write/read/snapshot histories`, async () => {
    const kinds: readonly Kind[] = ["graphWrite", "graphRead", "nodeWrite", "snapshot"];
    for (let seed = 0; seed < 32; seed++) {
      const owner = new WorkerGraph(repr);
      const records: Call[] = [];
      let clock = 0;
      try {
        assert.equal(await owner.addNode("A"), 1);
        const rotated = [...kinds.slice(seed % 4), ...kinds.slice(0, seed % 4)];
        await Promise.all(rotated.map((kind) => {
          const invocation = ++clock;
          const pending = kind === "graphWrite" ? owner.setGraphProperty("flag", true)
            : kind === "graphRead" ? owner.graphProperties()
            : kind === "nodeWrite" ? owner.setNodeProperty("A", "mark", "x")
            : owner.snapshot();
          return pending.then((outcome) => {
            records.push({ kind, invocation, response: ++clock, outcome });
          });
        }));
        assert.equal(admits(records, repr), true, `seed ${seed}`);
        const impossible = records.map((record) => record.kind === "snapshot"
          ? { ...record, outcome: { ...(record.outcome as WorkerGraphSnapshot), revision: 99 } }
          : record);
        assert.equal(admits(impossible, repr), false);
      } finally {
        await owner.close();
      }
    }
  });

  test(`WorkerGraph ${repr}: staggered property read and snapshot reject skipped write`, async () => {
    const owner = new WorkerGraph(repr);
    const records: Call[] = [];
    let clock = 0;
    try {
      await owner.addNode("A");
      const writeInvocation = ++clock;
      const write = await owner.setGraphProperty("flag", true);
      records.push({ kind: "graphWrite", invocation: writeInvocation, response: ++clock, outcome: write });
      const readInvocation = ++clock;
      const read = await owner.graphProperties();
      records.push({ kind: "graphRead", invocation: readInvocation, response: ++clock, outcome: read });
      const snapshotInvocation = ++clock;
      const snapshot = await owner.snapshot();
      records.push({ kind: "snapshot", invocation: snapshotInvocation, response: ++clock, outcome: snapshot });
      assert.equal(admits(records, repr), true);
      const skipped = records.map((record) => record.kind === "snapshot"
        ? { ...record, outcome: { ...snapshot, graphProperties: {} } }
        : record);
      assert.equal(admits(skipped, repr), false);
      const wrongRead = records.map((record) => record.kind === "graphRead"
        ? { ...record, outcome: {} }
        : record);
      assert.equal(admits(wrongRead, repr), false);
    } finally {
      await owner.close();
    }
  });
}
