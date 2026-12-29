import assert from "node:assert/strict";
import { test } from "node:test";
import { isDeepStrictEqual } from "node:util";
import { GraphRepr } from "../src/graph.js";
import { WorkerGraph } from "../src/worker-graph.js";
import type { WorkerGraphSnapshot } from "../src/worker-graph-wire.js";

type Kind = "remove" | "add" | "components" | "connected" | "snapshot";
type Outcome = number | boolean | string[][] | WorkerGraphSnapshot;
interface Call { kind: Kind; invocation: number; response: number; outcome: Outcome }

function permutations<T>(items: readonly T[]): T[][] {
  if (items.length === 0) return [[]];
  return items.flatMap((item, index) =>
    permutations([...items.slice(0, index), ...items.slice(index + 1)]).map((tail) => [item, ...tail]));
}

/** Independent three-node/edge model. Neither Graph nor returned snapshots
 * determine expected state. All labels have strict locale order. */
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
      } else if (call.kind === "components") {
        const expected = ab && ac ? [["A", "B", "C"]]
          : ab ? [["A", "B"], ["C"]]
          : ac ? [["A", "C"], ["B"]]
          : [["A"], ["B"], ["C"]];
        if (!isDeepStrictEqual(call.outcome, expected)) return false;
      } else if (call.kind === "connected") {
        if (call.outcome !== (ab && ac)) return false;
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
  test(`WorkerGraph ${repr}: 32 mixed connectivity/component histories`, async () => {
    const kinds: readonly Kind[] = ["remove", "add", "components", "connected", "snapshot"];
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
            : kind === "components" ? owner.connectedComponents()
            : kind === "connected" ? owner.isConnected()
            : owner.snapshot();
          return pending.then((outcome) => { records.push({ kind, invocation, response: ++clock, outcome }); });
        }));
        assert.equal(admits(records, repr), true, `seed ${seed}`);
        const wrongOrder = records.map((record) => record.kind === "components"
          ? { ...record, outcome: [["C", "B", "A"]] } : record);
        assert.equal(admits(wrongOrder, repr), false);
        const wrongConnected = records.map((record) => record.kind === "connected"
          ? { ...record, outcome: true } : record);
        // An overlapping connected read can legitimately see true after both
        // edges are present, so use an out-of-domain revision mutant here.
        const wrongRevision = wrongConnected.map((record) => record.kind === "remove"
          ? { ...record, outcome: 99 } : record);
        assert.equal(admits(wrongRevision, repr), false);
      } finally {
        await owner.close();
      }
    }
  });

  test(`WorkerGraph ${repr}: staggered post-delete read rejects stale components`, async () => {
    const owner = new WorkerGraph(repr);
    const records: Call[] = [];
    let clock = 0;
    try {
      await owner.addEdge("A", "B", 0);
      await owner.addNode("C");
      const removeInvocation = ++clock;
      const removed = await owner.removeEdge("A", "B");
      records.push({ kind: "remove", invocation: removeInvocation, response: ++clock, outcome: removed });
      const componentsInvocation = ++clock;
      const components = await owner.connectedComponents();
      records.push({ kind: "components", invocation: componentsInvocation, response: ++clock, outcome: components });
      const connectedInvocation = ++clock;
      const connected = await owner.isConnected();
      records.push({ kind: "connected", invocation: connectedInvocation, response: ++clock, outcome: connected });
      const snapshotInvocation = ++clock;
      const snapshot = await owner.snapshot();
      records.push({ kind: "snapshot", invocation: snapshotInvocation, response: ++clock, outcome: snapshot });
      assert.deepEqual(components, [["A"], ["B"], ["C"]]);
      assert.equal(connected, false);
      assert.equal(admits(records, repr), true);
      const stale = records.map((record) => record.kind === "components"
        ? { ...record, outcome: [["A", "B"], ["C"]] } : record);
      assert.equal(admits(stale, repr), false);
    } finally {
      await owner.close();
    }
  });
}
