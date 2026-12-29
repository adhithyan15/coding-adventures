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
  assert.deepEqual(await owner.neighbors("A"), ["B"]);
  assert.deepEqual(await owner.neighborsWeighted("A"), [["B", 0]]);
  assert.equal(await owner.degree("A"), 1);
  assert.deepEqual(await owner.bfs("A"), ["A", "B"]);
  assert.deepEqual(await owner.dfs("A"), ["A", "B"]);
  assert.equal(await owner.isConnected(), true);
  assert.deepEqual(await owner.connectedComponents(), [["A", "B"]]);
  assert.equal(await owner.hasCycle(), false);
  assert.deepEqual(await owner.minimumSpanningTree(), [["A", "B", 0]]);
  assert.deepEqual(await owner.shortestPath("A", "B"), ["A", "B"]);
  assert.deepEqual(await owner.shortestPath("A", "missing"), []);
  assert.equal(await owner.setGraphProperty("site", "external"), 3);
  assert.deepEqual(await owner.graphProperties(), { site: "external" });
  assert.equal(await owner.setNodeProperty("A", "kind", "origin"), 4);
  assert.deepEqual(await owner.nodeProperties("A"), { kind: "origin" });
  assert.equal(await owner.setEdgeProperty("B", "A", "weight", 2), 5);
  assert.deepEqual(await owner.edgeProperties("A", "B"), { route: "zero", weight: 2 });
  assert.equal(await owner.removeEdgeProperty("A", "B", "weight"), 6);
  assert.equal(await owner.edgeWeight("B", "A"), 1);
  assert.equal(await owner.removeNodeProperty("A", "kind"), 7);
  assert.deepEqual(await owner.nodeProperties("A"), {});
  assert.equal(await owner.removeGraphProperty("site"), 8);
  assert.deepEqual(await owner.graphProperties(), {});
  assert.equal(await owner.setEdgeProperty("A", "B", "mark", true), 9);
  assert.equal(await owner.removeEdgeProperty("B", "A", "mark"), 10);
  assert.deepEqual(await owner.edgeProperties("A", "B"), { route: "zero", weight: 1 });
  const bag = await owner.edgeProperties("A", "B");
  bag.route = "consumer edit";
  assert.equal((await owner.edgeProperties("A", "B")).route, "zero");
  await assert.rejects(owner.setEdgeProperty("A", "B", "weight", -1), /weight/i);
  await assert.rejects(owner.setGraphProperty("__proto__", "bad"), /property/i);
  assert.equal(await owner.removeEdge("B", "A"), 11);
  assert.deepEqual(await owner.neighbors("A"), []);
  assert.deepEqual(await owner.neighborsWeighted("B"), []);
  assert.equal(await owner.degree("A"), 0);
  assert.deepEqual(await owner.bfs("A"), ["A"]);
  assert.deepEqual(await owner.dfs("B"), ["B"]);
  assert.equal(await owner.isConnected(), false);
  assert.deepEqual(await owner.connectedComponents(), [["A"], ["B"]]);
  assert.equal(await owner.hasEdge("A", "B"), false);
  await assert.rejects(owner.edgeWeight("A", "B"), /Edge not found/);
  assert.equal(await owner.removeNode("A"), 12);
  assert.deepEqual((await owner.snapshot()).nodes.map((node) => node.label), ["B"]);
  assert.equal(await owner.isConnected(), true);
  assert.deepEqual(await owner.connectedComponents(), [["B"]]);
  assert.equal(await owner.hasCycle(), false);
  assert.deepEqual(await owner.minimumSpanningTree(), []);
  assert.deepEqual(await owner.shortestPath("A", "B"), []);
  assert.equal(await owner.addEdge("B", "B", 0), 13);
  assert.equal(await owner.hasCycle(), true);
  assert.equal(await owner.removeEdge("B", "B"), 14);
  assert.equal(await owner.hasCycle(), false);
  // This compile-only branch also checks that the installed declaration rejects
  // object labels at a strict external call site.
  if (false) {
    // @ts-expect-error object labels cannot cross the worker clone boundary
    void owner.addNode({ id: "A" });
    // @ts-expect-error object labels cannot cross the worker clone boundary
    void owner.removeNode({ id: "A" });
    // @ts-expect-error property values must be finite scalar types at call sites
    void owner.setGraphProperty("bad", { mutable: true });
    // @ts-expect-error object labels cannot cross adjacency-read boundary
    void owner.neighbors({ id: "A" });
    // @ts-expect-error object labels cannot cross traversal boundary
    void owner.bfs({ id: "A" });
    // @ts-expect-error object labels cannot cross traversal boundary
    void owner.dfs({ id: "A" });
    // @ts-expect-error object labels cannot cross shortest-path boundary
    void owner.shortestPath({ id: "A" }, "B");
  }
  console.log("strict packed WorkerGraph consumer PASS");
} finally {
  await owner.close();
}
