import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { GraphRepr, type GraphPropertyBag, type GraphPropertyValue } from "../src/graph.js";
import { Graph } from "../src/graph.js";
import { shortestPath as ordinaryShortestPath } from "../src/algorithms.js";
import { minimumSpanningTree as ordinaryMinimumSpanningTree } from "../src/algorithms.js";
import { WorkerGraph } from "../src/worker-graph.js";
import type { WorkerGraphSnapshot } from "../src/worker-graph-wire.js";

const labels = ["A", "B", "C", "D", "A\0B", "\0"] as const;

/** Independent structural pair map. No Graph class or Graph helpers. */
class OrderedModel {
  readonly graphProperties: GraphPropertyBag = {};
  readonly nodes = new Map<string, GraphPropertyBag>();
  readonly edges = new Map<string, Map<string, { weight: number; properties: GraphPropertyBag }>>();
  readonly adjacency = new Map<string, Map<string, number>>();
  revision = 0;

  addNode(label: string, properties: GraphPropertyBag = {}): number {
    this.nodes.set(label, { ...(this.nodes.get(label) ?? {}), ...properties });
    if (!this.adjacency.has(label)) this.adjacency.set(label, new Map());
    return ++this.revision;
  }

  addEdge(left: string, right: string, weight: number, properties: GraphPropertyBag = {}): number {
    if (!this.nodes.has(left)) this.nodes.set(left, {});
    if (!this.nodes.has(right)) this.nodes.set(right, {});
    if (!this.adjacency.has(left)) this.adjacency.set(left, new Map());
    if (!this.adjacency.has(right)) this.adjacency.set(right, new Map());
    this.adjacency.get(left)!.set(right, weight);
    this.adjacency.get(right)!.set(left, weight);
    const order = [...this.nodes.keys()];
    const a = order.indexOf(left) <= order.indexOf(right) ? left : right;
    const b = a === left ? right : left;
    let neighbors = this.edges.get(a);
    if (neighbors === undefined) {
      neighbors = new Map();
      this.edges.set(a, neighbors);
    }
    const before = neighbors.get(b)?.properties ?? {};
    neighbors.set(b, { weight, properties: { ...before, ...properties, weight } });
    return ++this.revision;
  }

  hasNode(label: string): boolean {
    return this.nodes.has(label);
  }

  private edge(left: string, right: string): { weight: number; properties: GraphPropertyBag } | undefined {
    return this.edges.get(left)?.get(right) ?? this.edges.get(right)?.get(left);
  }

  hasEdge(left: string, right: string): boolean {
    return this.edge(left, right) !== undefined;
  }

  edgeWeight(left: string, right: string): number | undefined {
    return this.edge(left, right)?.weight;
  }

  neighbors(label: string, repr: GraphRepr): string[] | undefined {
    const adjacent = this.adjacency.get(label);
    if (adjacent === undefined) return undefined;
    return repr === GraphRepr.ADJACENCY_LIST
      ? [...adjacent.keys()]
      : [...this.nodes.keys()].filter((candidate) => adjacent.has(candidate));
  }

  neighborsWeighted(label: string, repr: GraphRepr): Array<[string, number]> | undefined {
    const labels = this.neighbors(label, repr);
    return labels?.map((neighbor) => [neighbor, this.adjacency.get(label)!.get(neighbor)!]);
  }

  /** Independent traversal over the structural adjacency model. Stable sort
   * preserves each representation's neighbor order for collation ties. */
  traverse(start: string, repr: GraphRepr, kind: "bfs" | "dfs"): string[] | undefined {
    if (!this.nodes.has(start)) return undefined;
    const result: string[] = [];
    const visited = new Set<string>();
    const frontier = [start];
    if (kind === "bfs") visited.add(start);
    while (frontier.length > 0) {
      const node = kind === "bfs" ? frontier.shift()! : frontier.pop()!;
      if (kind === "dfs") {
        if (visited.has(node)) continue;
        visited.add(node);
      }
      result.push(node);
      const next = this.neighbors(node, repr)!.sort((a, b) => a.localeCompare(b));
      if (kind === "dfs") next.reverse();
      for (const neighbor of next) {
        if (!visited.has(neighbor)) {
          if (kind === "bfs") visited.add(neighbor);
          frontier.push(neighbor);
        }
      }
    }
    return result;
  }

  /** Separate adjacency-map component oracle. Do not query Graph or snapshots. */
  components(repr: GraphRepr): string[][] {
    const unseen = new Set(this.nodes.keys());
    const result: string[][] = [];
    while (unseen.size > 0) {
      const seed = [...unseen].sort((a, b) => a.localeCompare(b))[0];
      const members = this.traverse(seed, repr, "bfs")!;
      result.push(members);
      for (const member of members) unseen.delete(member);
    }
    return result;
  }

  isConnected(repr: GraphRepr): boolean {
    return this.components(repr).length <= 1;
  }

  /** Independent undirected union-find cycle oracle over one stored pair per
   * edge. It never calls Graph or an ordinary algorithm. */
  hasCycle(): boolean {
    const parent = new Map([...this.nodes.keys()].map((label) => [label, label]));
    function root(label: string): string {
      let current = label;
      while (parent.get(current) !== current) current = parent.get(current)!;
      return current;
    }
    for (const [left, neighbors] of this.edges) {
      for (const right of neighbors.keys()) {
        const a = root(left);
        const b = root(right);
        if (a === b) return true;
        parent.set(a, b);
      }
    }
    return false;
  }

  /** Independent simple-path cost oracle over the structural model. It does
   * not call Graph, algorithms, or snapshots. */
  shortestCost(start: string, end: string): "missing" | "disconnected" | "overflow" | number {
    if (!this.nodes.has(start) || !this.nodes.has(end)) return "missing";
    if (start === end) return 0;
    let connected = false;
    let best = Number.POSITIVE_INFINITY;
    const visit = (node: string, seen: Set<string>, cost: number): void => {
      if (node === end) {
        connected = true;
        if (cost < best) best = cost;
        return;
      }
      for (const [neighbor, weight] of this.adjacency.get(node)!) {
        if (seen.has(neighbor)) continue;
        seen.add(neighbor);
        visit(neighbor, seen, cost + weight);
        seen.delete(neighbor);
      }
    };
    visit(start, new Set([start]), 0);
    return !connected ? "disconnected" : Number.isFinite(best) ? best : "overflow";
  }

  pathCost(start: string, end: string, path: readonly string[]): number | undefined {
    if (path.length === 0 || path[0] !== start || path[path.length - 1] !== end) return undefined;
    if (new Set(path).size !== path.length) return undefined;
    let cost = 0;
    for (let index = 1; index < path.length; index++) {
      const weight = this.adjacency.get(path[index - 1])?.get(path[index]);
      if (weight === undefined) return undefined;
      cost += weight;
    }
    return cost;
  }

  /** Independent finite subset oracle over the structural edge map. */
  minimumTreeCost(): "edgeless" | "disconnected" | number {
    const labels = [...this.nodes.keys()];
    const edges: Array<[string, string, number]> = [];
    for (const [left, neighbors] of this.edges) {
      for (const [right, edge] of neighbors) edges.push([left, right, edge.weight]);
    }
    if (edges.length === 0) return "edgeless";
    if (labels.length <= 1) return 0;
    let best = Number.POSITIVE_INFINITY;
    const chosen: Array<[string, string, number]> = [];
    const evaluate = (): void => {
      const parent = new Map(labels.map((label) => [label, label]));
      const root = (label: string): string => {
        let current = label;
        while (parent.get(current) !== current) current = parent.get(current)!;
        return current;
      };
      let total = 0;
      for (const [left, right, weight] of chosen) {
        const a = root(left);
        const b = root(right);
        if (a === b) return;
        parent.set(a, b);
        total += weight;
      }
      if (new Set(labels.map(root)).size === 1 && total < best) best = total;
    };
    const select = (next: number): void => {
      if (chosen.length === labels.length - 1) {
        evaluate();
        return;
      }
      if (chosen.length + edges.length - next < labels.length - 1) return;
      for (let index = next; index < edges.length; index++) {
        chosen.push(edges[index]);
        select(index + 1);
        chosen.pop();
      }
    };
    select(0);
    return Number.isFinite(best) ? best : "disconnected";
  }

  acceptsTree(outcome: ReadonlyArray<readonly [string, string, number]> | "disconnected"): boolean {
    const expected = this.minimumTreeCost();
    if (expected === "disconnected") return outcome === "disconnected";
    if (outcome === "disconnected") return false;
    if (expected === "edgeless") return outcome.length === 0;
    const labels = [...this.nodes.keys()];
    if (outcome.length !== Math.max(0, labels.length - 1)) return false;
    const parent = new Map(labels.map((label) => [label, label]));
    const root = (label: string): string => {
      let current = label;
      while (parent.get(current) !== current) current = parent.get(current)!;
      return current;
    };
    let total = 0;
    for (const [left, right, weight] of outcome) {
      if (this.adjacency.get(left)?.get(right) !== weight) return false;
      const a = root(left);
      const b = root(right);
      if (a === b) return false;
      parent.set(a, b);
      total += weight;
    }
    return new Set(labels.map(root)).size === 1 && total === expected;
  }

  removeEdge(left: string, right: string): number | undefined {
    if (!this.hasEdge(left, right)) return undefined;
    if (this.edges.get(left)?.delete(right) !== true) this.edges.get(right)?.delete(left);
    this.adjacency.get(left)!.delete(right);
    this.adjacency.get(right)!.delete(left);
    return ++this.revision;
  }

  removeNode(label: string): number | undefined {
    if (!this.nodes.delete(label)) return undefined;
    this.edges.delete(label);
    for (const neighbors of this.edges.values()) neighbors.delete(label);
    this.adjacency.delete(label);
    for (const neighbors of this.adjacency.values()) neighbors.delete(label);
    return ++this.revision;
  }

  setGraphProperty(key: string, value: GraphPropertyValue): number {
    this.graphProperties[key] = value;
    return ++this.revision;
  }

  removeGraphProperty(key: string): number {
    delete this.graphProperties[key];
    return ++this.revision;
  }

  nodeProperties(label: string): GraphPropertyBag | undefined {
    const properties = this.nodes.get(label);
    return properties === undefined ? undefined : { ...properties };
  }

  setNodeProperty(label: string, key: string, value: GraphPropertyValue): number | undefined {
    const properties = this.nodes.get(label);
    if (properties === undefined) return undefined;
    properties[key] = value;
    return ++this.revision;
  }

  removeNodeProperty(label: string, key: string): number | undefined {
    const properties = this.nodes.get(label);
    if (properties === undefined) return undefined;
    delete properties[key];
    return ++this.revision;
  }

  edgeProperties(left: string, right: string): GraphPropertyBag | undefined {
    const edge = this.edge(left, right);
    return edge === undefined ? undefined : { ...edge.properties, weight: edge.weight };
  }

  setEdgeProperty(left: string, right: string, key: string, value: GraphPropertyValue): number | undefined {
    const edge = this.edge(left, right);
    if (edge === undefined) return undefined;
    if (key === "weight") {
      edge.weight = value as number;
      this.adjacency.get(left)!.set(right, edge.weight);
      this.adjacency.get(right)!.set(left, edge.weight);
    }
    edge.properties[key] = value;
    return ++this.revision;
  }

  removeEdgeProperty(left: string, right: string, key: string): number | undefined {
    const edge = this.edge(left, right);
    if (edge === undefined) return undefined;
    if (key === "weight") {
      edge.weight = 1;
      edge.properties.weight = 1;
      this.adjacency.get(left)!.set(right, 1);
      this.adjacency.get(right)!.set(left, 1);
    } else {
      delete edge.properties[key];
    }
    return ++this.revision;
  }

  snapshot(repr: GraphRepr): WorkerGraphSnapshot {
    const edges: WorkerGraphSnapshot["edges"] = [];
    for (const [a, neighbors] of this.edges) {
      for (const [b, edge] of neighbors) {
        const lexical = a.localeCompare(b) <= 0 ? [a, b] : [b, a];
        edges.push({
          left: repr === GraphRepr.ADJACENCY_LIST ? lexical[0] : a,
          right: repr === GraphRepr.ADJACENCY_LIST ? lexical[1] : b,
          weight: edge.weight,
          properties: { ...edge.properties },
        });
      }
    }
    edges.sort((a, b) => a.weight - b.weight || a.left.localeCompare(b.left) || a.right.localeCompare(b.right));
    return {
      revision: this.revision,
      repr,
      graphProperties: { ...this.graphProperties },
      nodes: [...this.nodes].map(([label, properties]) => ({ label, properties: { ...properties } })),
      edges,
    };
  }
}

function rng(seed: number): () => number {
  let state = seed >>> 0;
  return () => {
    state ^= state << 13;
    state ^= state >>> 17;
    state ^= state << 5;
    return state >>> 0;
  };
}

function acceptsPathOutcome(
  model: OrderedModel, start: string, end: string, outcome: readonly string[] | "overflow",
): boolean {
  const expected = model.shortestCost(start, end);
  if (expected === "overflow") return outcome === "overflow";
  if (outcome === "overflow") return false;
  if (expected === "missing" || expected === "disconnected") return outcome.length === 0;
  return model.pathCost(start, end, outcome) === expected;
}

async function replay(owner: WorkerGraph, model: OrderedModel, repr: GraphRepr, bytes: readonly number[]): Promise<void> {
  for (let step = 0; step < bytes.length; step++) {
    const byte = bytes[step];
    const left = labels[(byte >>> 2) % labels.length];
    const right = labels[(byte >>> 5) % labels.length];
    if (byte % 20 === 0) {
      const properties = { mark: `${step % 13}` };
      assert.equal(await owner.addNode(left, properties), model.addNode(left, properties));
    } else if (byte % 20 === 1) {
      const weight = (byte >>> 1) % 5;
      const properties = { tag: `${step % 17}` };
      assert.equal(await owner.addEdge(left, right, weight, properties), model.addEdge(left, right, weight, properties));
    } else if (byte % 20 === 2) {
      const expected = model.removeNode(left);
      if (expected === undefined) await assert.rejects(owner.removeNode(left), /Node not found/);
      else assert.equal(await owner.removeNode(left), expected);
    } else if (byte % 20 === 3) {
      const expected = model.removeEdge(left, right);
      if (expected === undefined) await assert.rejects(owner.removeEdge(left, right), /Edge not found/);
      else assert.equal(await owner.removeEdge(left, right), expected);
    } else if (byte % 20 === 4) {
      assert.equal(await owner.hasNode(left), model.hasNode(left));
    } else if (byte % 20 === 5) {
      assert.equal(await owner.hasEdge(left, right), model.hasEdge(left, right));
    } else if (byte % 20 === 6) {
      const expected = model.edgeWeight(left, right);
      if (expected === undefined) await assert.rejects(owner.edgeWeight(left, right), /Edge not found/);
      else assert.equal(await owner.edgeWeight(left, right), expected);
    } else if (byte % 20 === 7) {
      assert.deepEqual(await owner.snapshot(), model.snapshot(repr));
    } else if (byte % 20 === 8) {
      assert.deepEqual(await owner.graphProperties(), { ...model.graphProperties });
    } else if (byte % 20 === 9) {
      const key = `g${step % 3}`;
      const value = (byte >>> 1) % 4;
      assert.equal(await owner.setGraphProperty(key, value), model.setGraphProperty(key, value));
    } else if (byte % 20 === 10) {
      const key = `g${step % 3}`;
      assert.equal(await owner.removeGraphProperty(key), model.removeGraphProperty(key));
    } else if (byte % 20 === 11) {
      const expected = model.nodeProperties(left);
      if (expected === undefined) await assert.rejects(owner.nodeProperties(left), /Node not found/);
      else assert.deepEqual(await owner.nodeProperties(left), expected);
    } else if (byte % 20 === 12) {
      const key = `n${step % 3}`;
      const expected = model.setNodeProperty(left, key, true);
      if (expected === undefined) await assert.rejects(owner.setNodeProperty(left, key, true), /Node not found/);
      else assert.equal(await owner.setNodeProperty(left, key, true), expected);
    } else if (byte % 20 === 13) {
      const key = `n${step % 3}`;
      const expected = model.removeNodeProperty(left, key);
      if (expected === undefined) await assert.rejects(owner.removeNodeProperty(left, key), /Node not found/);
      else assert.equal(await owner.removeNodeProperty(left, key), expected);
    } else if (byte % 20 === 14) {
      const expected = model.edgeProperties(left, right);
      if (expected === undefined) await assert.rejects(owner.edgeProperties(left, right), /Edge not found/);
      else assert.deepEqual(await owner.edgeProperties(left, right), expected);
    } else if (byte % 20 === 15) {
      const key = (byte & 32) === 0 ? "weight" : "tag";
      const value = key === "weight" ? (byte >>> 4) % 3 : `v${step % 5}`;
      const expected = model.setEdgeProperty(left, right, key, value);
      if (expected === undefined) await assert.rejects(owner.setEdgeProperty(left, right, key, value), /Edge not found/);
      else assert.equal(await owner.setEdgeProperty(left, right, key, value), expected);
    } else if (byte % 20 === 16) {
      const key = (byte & 32) === 0 ? "weight" : "tag";
      const expected = model.removeEdgeProperty(left, right, key);
      if (expected === undefined) await assert.rejects(owner.removeEdgeProperty(left, right, key), /Edge not found/);
      else assert.equal(await owner.removeEdgeProperty(left, right, key), expected);
    } else if (byte % 20 === 17) {
      const expected = model.neighbors(left, repr);
      if (expected === undefined) await assert.rejects(owner.neighbors(left), /Node not found/);
      else assert.deepEqual(await owner.neighbors(left), expected);
    } else if (byte % 20 === 18) {
      const expected = model.neighborsWeighted(left, repr);
      if (expected === undefined) await assert.rejects(owner.neighborsWeighted(left), /Node not found/);
      else assert.deepEqual(await owner.neighborsWeighted(left), expected);
    } else {
      const expected = model.neighbors(left, repr);
      if (expected === undefined) await assert.rejects(owner.degree(left), /Node not found/);
      else assert.equal(await owner.degree(left), expected.length);
    }
  }
  assert.deepEqual(await owner.snapshot(), model.snapshot(repr));
  assert.deepEqual(await owner.connectedComponents(), model.components(repr));
  assert.equal(await owner.isConnected(), model.isConnected(repr));
  assert.equal(await owner.hasCycle(), model.hasCycle());
  if (model.minimumTreeCost() === "disconnected") {
    await assert.rejects(owner.minimumSpanningTree(), /minimumSpanningTree: graph is not connected/);
    assert.equal(model.acceptsTree("disconnected"), true);
  } else {
    assert.equal(model.acceptsTree(await owner.minimumSpanningTree()), true);
  }
  const start = labels[bytes[0] % labels.length];
  const end = labels[bytes[bytes.length - 1] % labels.length];
  const path = await owner.shortestPath(start, end);
  assert.equal(acceptsPathOutcome(model, start, end, path), true);
  for (const start of [labels[bytes[0] % labels.length], labels[bytes[bytes.length - 1] % labels.length]]) {
    for (const kind of ["bfs", "dfs"] as const) {
      const expected = model.traverse(start, repr, kind);
      const actual = owner[kind](start);
      if (expected === undefined) await assert.rejects(actual, /Node not found/);
      else assert.deepEqual(await actual, expected);
    }
  }
}

test("independent model rejects skipped deletion and fabricated query values", () => {
  const model = new OrderedModel();
  model.addEdge("A", "B", 0);
  const before = model.snapshot(GraphRepr.ADJACENCY_LIST);
  model.removeEdge("A", "B");
  assert.notDeepEqual(before, model.snapshot(GraphRepr.ADJACENCY_LIST));
  assert.equal(model.hasEdge("A", "B"), false);
  assert.notEqual(true, model.hasEdge("A", "B"));
});

test("independent simple-path model separates missing, disconnected, overflow, and finite routes", () => {
  const model = new OrderedModel();
  assert.equal(acceptsPathOutcome(model, "A", "C", []), true);
  assert.equal(acceptsPathOutcome(model, "A", "C", ["A", "C"]), false);
  model.addNode("A");
  model.addNode("C");
  assert.equal(acceptsPathOutcome(model, "A", "C", []), true);
  assert.equal(acceptsPathOutcome(model, "A", "C", "overflow"), false);
  model.addEdge("A", "B", Number.MAX_VALUE);
  model.addEdge("B", "C", Number.MAX_VALUE);
  assert.equal(acceptsPathOutcome(model, "A", "C", "overflow"), true);
  assert.equal(acceptsPathOutcome(model, "A", "C", []), false); // fabricated disconnected outcome
  assert.equal(acceptsPathOutcome(model, "A", "C", ["A", "B", "C"]), false);
  model.addEdge("A", "C", 0);
  assert.equal(acceptsPathOutcome(model, "A", "C", ["A", "C"]), true);
  assert.equal(acceptsPathOutcome(model, "A", "C", ["A", "B", "C"]), false); // wrong cost
  assert.equal(acceptsPathOutcome(model, "A", "C", "overflow"), false);
});

test("independent spanning-tree oracle rejects edgeless, disconnected, and wrong-total mutants", () => {
  const model = new OrderedModel();
  model.addNode("A");
  model.addNode("B");
  assert.equal(model.acceptsTree([]), true);
  assert.equal(model.acceptsTree("disconnected"), false); // edgeless is not the edge-present error
  model.addEdge("A", "A", 0);
  assert.equal(model.acceptsTree("disconnected"), true);
  assert.equal(model.acceptsTree([]), false); // edge-present isolate is disconnected
  model.addEdge("A", "B", 1);
  assert.equal(model.acceptsTree([["A", "B", 1]]), true);
  assert.equal(model.acceptsTree([["A", "B", 2]]), false); // fabricated wrong weight
  model.addEdge("A", "B", 2);
  assert.equal(model.acceptsTree([["A", "B", 1]]), false); // stale post-write tree
});

for (const repr of [GraphRepr.ADJACENCY_LIST, GraphRepr.ADJACENCY_MATRIX]) {
  test(`WorkerGraph ${repr}: 36 finite property states and model mutants`, async () => {
    const graphValues = [null, true, "g"] as const;
    const nodeValues = [false, 2] as const;
    const weights = [0, 1, 2] as const;
    const tags = [null, "road"] as const;
    for (const graphValue of graphValues) for (const nodeValue of nodeValues)
      for (const weight of weights) for (const tag of tags) {
        const owner = new WorkerGraph(repr);
        const model = new OrderedModel();
        try {
          assert.equal(await owner.addEdge("A", "B", 0), model.addEdge("A", "B", 0));
          assert.equal(await owner.setGraphProperty("g", graphValue), model.setGraphProperty("g", graphValue));
          assert.equal(await owner.setNodeProperty("A", "n", nodeValue), model.setNodeProperty("A", "n", nodeValue));
          assert.equal(await owner.setEdgeProperty("B", "A", "tag", tag), model.setEdgeProperty("B", "A", "tag", tag));
          assert.equal(await owner.setEdgeProperty("A", "B", "weight", weight), model.setEdgeProperty("A", "B", "weight", weight));
          const expected = model.snapshot(repr);
          assert.deepEqual(await owner.snapshot(), expected);
          assert.deepEqual(await owner.graphProperties(), { ...model.graphProperties });
          assert.deepEqual(await owner.nodeProperties("A"), model.nodeProperties("A"));
          assert.deepEqual(await owner.edgeProperties("B", "A"), model.edgeProperties("B", "A"));
          const detached = await owner.edgeProperties("A", "B");
          detached.tag = "caller edit";
          assert.deepEqual(await owner.edgeProperties("A", "B"), model.edgeProperties("A", "B"));
          const skippedWrite = { ...expected, graphProperties: {} };
          assert.notDeepEqual(skippedWrite, expected);
          assert.equal(await owner.removeEdgeProperty("B", "A", "weight"), model.removeEdgeProperty("B", "A", "weight"));
          const reset = model.snapshot(repr);
          assert.deepEqual(await owner.snapshot(), reset);
          const badReset = { ...reset, edges: reset.edges.map((edge) => ({
            ...edge, weight: 9, properties: { ...edge.properties, weight: 9 },
          })) };
          assert.notDeepEqual(badReset, reset);
        } finally {
          await owner.close();
        }
      }
  });

  test(`WorkerGraph ${repr}: all 27 two-node edge states and deletion`, async () => {
    const pairs = [["A", "A"], ["A", "B"], ["B", "B"]] as const;
    for (let assignment = 0; assignment < 27; assignment++) {
      const owner = new WorkerGraph(repr);
      const model = new OrderedModel();
      try {
        assert.equal(await owner.addNode("A"), model.addNode("A"));
        assert.equal(await owner.addNode("B"), model.addNode("B"));
        let digits = assignment;
        for (const [left, right] of pairs) {
          const digit = digits % 3;
          digits = Math.floor(digits / 3);
          if (digit !== 0) {
            const weight = digit === 1 ? 0 : 2;
            assert.equal(await owner.addEdge(left, right, weight), model.addEdge(left, right, weight));
          }
        }
        assert.deepEqual(await owner.snapshot(), model.snapshot(repr));
        for (const label of ["A", "B"]) {
          assert.deepEqual(await owner.neighbors(label), model.neighbors(label, repr));
          assert.deepEqual(await owner.neighborsWeighted(label), model.neighborsWeighted(label, repr));
          assert.equal(await owner.degree(label), model.neighbors(label, repr)!.length);
        }
        assert.equal(await owner.removeNode("A"), model.removeNode("A"));
        assert.deepEqual(await owner.snapshot(), model.snapshot(repr));
        assert.equal(await owner.hasNode("A"), false);
        assert.deepEqual(await owner.neighbors("B"), model.neighbors("B", repr));
        await assert.rejects(owner.neighbors("A"), /Node not found/);
      } finally {
        await owner.close();
      }
    }
  });

  test(`WorkerGraph ${repr}: all 64 three-node edge-presence states`, async () => {
    const pairs = [["A", "A"], ["A", "B"], ["A", "C"], ["B", "B"], ["B", "C"], ["C", "C"]] as const;
    for (let mask = 0; mask < 64; mask++) {
      const owner = new WorkerGraph(repr);
      const model = new OrderedModel();
      try {
        for (const label of ["A", "B", "C"]) {
          assert.equal(await owner.addNode(label), model.addNode(label));
        }
        for (let edge = 0; edge < pairs.length; edge++) {
          if ((mask & (1 << edge)) === 0) continue;
          const [left, right] = pairs[edge];
          const weight = edge % 2 === 0 ? 0 : 2;
          assert.equal(await owner.addEdge(left, right, weight), model.addEdge(left, right, weight));
        }
        for (const start of ["A", "B", "C"]) {
          assert.deepEqual(await owner.bfs(start), model.traverse(start, repr, "bfs"));
          assert.deepEqual(await owner.dfs(start), model.traverse(start, repr, "dfs"));
        }
        assert.equal((await owner.snapshot()).revision, model.revision);
        assert.deepEqual(await owner.connectedComponents(), model.components(repr));
        assert.equal(await owner.isConnected(), model.isConnected(repr));
        assert.equal(await owner.hasCycle(), model.hasCycle());
        if (model.minimumTreeCost() === "disconnected") {
          await assert.rejects(owner.minimumSpanningTree(), /minimumSpanningTree: graph is not connected/);
        } else {
          assert.equal(model.acceptsTree(await owner.minimumSpanningTree()), true);
        }
      } finally {
        await owner.close();
      }
    }
  });

  test(`WorkerGraph ${repr}: 64 finite weighted three-node path states`, async () => {
    const pairs = [["A", "B"], ["A", "C"], ["B", "C"]] as const;
    for (let assignment = 0; assignment < 64; assignment++) {
      const owner = new WorkerGraph(repr);
      const model = new OrderedModel();
      const ordinary = new Graph<string>(repr);
      try {
        for (const label of ["A", "B", "C"]) {
          assert.equal(await owner.addNode(label), model.addNode(label));
          ordinary.addNode(label);
        }
        let digits = assignment;
        for (const [left, right] of pairs) {
          const digit = digits % 4;
          digits = Math.floor(digits / 4);
          if (digit === 0) continue;
          const weight = digit - 1;
          assert.equal(await owner.addEdge(left, right, weight), model.addEdge(left, right, weight));
          ordinary.addEdge(left, right, weight);
        }
        for (const start of ["A", "B", "C"]) for (const end of ["A", "B", "C"]) {
          const actual = await owner.shortestPath(start, end);
          assert.equal(acceptsPathOutcome(model, start, end, actual), true);
          assert.deepEqual(actual, ordinaryShortestPath(ordinary, start, end));
        }
        if (model.minimumTreeCost() === "disconnected") {
          assert.throws(() => ordinaryMinimumSpanningTree(ordinary), /minimumSpanningTree: graph is not connected/);
          await assert.rejects(owner.minimumSpanningTree(), /minimumSpanningTree: graph is not connected/);
        } else {
          const actual = await owner.minimumSpanningTree();
          assert.equal(model.acceptsTree(actual), true);
          assert.deepEqual(actual, [...ordinaryMinimumSpanningTree(ordinary)]);
        }
        assert.equal((await owner.snapshot()).revision, model.revision);
      } finally {
        await owner.close();
      }
    }
  });

  test(`WorkerGraph ${repr}: independent model preserves collation ties`, async () => {
    const owner = new WorkerGraph(repr);
    const model = new OrderedModel();
    try {
      for (const label of ["root", "é", "e\u0301"]) {
        assert.equal(await owner.addNode(label), model.addNode(label));
      }
      assert.equal(await owner.addEdge("root", "e\u0301", 0), model.addEdge("root", "e\u0301", 0));
      assert.equal(await owner.addEdge("root", "é", 1), model.addEdge("root", "é", 1));
      assert.deepEqual(await owner.bfs("root"), model.traverse("root", repr, "bfs"));
      assert.deepEqual(await owner.dfs("root"), model.traverse("root", repr, "dfs"));
      assert.deepEqual(await owner.connectedComponents(), model.components(repr));
      assert.equal(await owner.isConnected(), model.isConnected(repr));
      assert.equal(await owner.hasCycle(), model.hasCycle());
    } finally {
      await owner.close();
    }
  });

  test(`WorkerGraph ${repr}: 64 seeded independent 32-step histories`, async () => {
    const owner = new WorkerGraph(repr);
    const model = new OrderedModel();
    try {
      for (let seed = 1; seed <= 64; seed++) {
        const next = rng(seed * 0x9e3779b1);
        await replay(owner, model, repr, Array.from({ length: 32 }, () => next() & 255));
      }
    } finally {
      await owner.close();
    }
  });

  test(`WorkerGraph ${repr}: 256 checked-in 64-byte histories`, async () => {
    const lines = readFileSync(new URL("../../verification/worker-graph-corpus.txt", import.meta.url), "utf8")
      .trim().split("\n");
    assert.equal(lines.length, 256);
    const owner = new WorkerGraph(repr);
    const model = new OrderedModel();
    try {
      for (const line of lines) {
        assert.match(line, /^[0-9a-f]{128}$/);
        await replay(owner, model, repr, [...Buffer.from(line, "hex")]);
      }
    } finally {
      await owner.close();
    }
  });
}
