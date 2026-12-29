import assert from "node:assert/strict";
import { GraphRepr } from "@coding-adventures/graph";
import { WorkerGraph } from "@coding-adventures/graph/worker";

const owner = new WorkerGraph(GraphRepr.ADJACENCY_MATRIX);
try {
  assert.equal(await owner.addNode("A", { kind: "start" }), 1);
  assert.equal(await owner.addEdge("A", "B", 0, { route: "zero" }), 2);
  const first = await owner.snapshot();
  assert.deepEqual(first.nodes.map((node) => node.label), ["A", "B"]);
  assert.deepEqual(first.edges, [{
    left: "A", right: "B", weight: 0, properties: { route: "zero", weight: 0 },
  }]);
  first.nodes[0].properties.kind = "consumer edit";
  assert.equal((await owner.snapshot()).nodes[0].properties.kind, "start");
  assert.equal(await owner.hasNode("A"), true);
  assert.equal(await owner.hasEdge("B", "A"), true);
  assert.equal(await owner.edgeWeight("B", "A"), 0);
  assert.equal(await owner.removeEdge("B", "A"), 3);
  assert.equal(await owner.hasEdge("A", "B"), false);
  await assert.rejects(owner.edgeWeight("A", "B"), /Edge not found/);
  assert.equal(await owner.removeNode("A"), 4);
  assert.deepEqual((await owner.snapshot()).nodes.map((node) => node.label), ["B"]);
  // This compile-only branch also checks that the installed declaration rejects
  // object labels at a strict external call site.
  if (false) {
    // @ts-expect-error object labels cannot cross the worker clone boundary
    void owner.addNode({ id: "A" });
    // @ts-expect-error object labels cannot cross the worker clone boundary
    void owner.removeNode({ id: "A" });
  }
  console.log("strict packed WorkerGraph consumer PASS");
} finally {
  await owner.close();
}
