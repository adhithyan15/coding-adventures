import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { GraphRepr, type GraphPropertyBag } from "../src/graph.js";
import { WorkerGraph } from "../src/worker-graph.js";
import type { WorkerGraphSnapshot } from "../src/worker-graph-wire.js";

const labels = ["A", "B", "C", "D", "A\0B", "\0"] as const;

/** Independent structural pair map. No Graph class or Graph helpers. */
class OrderedModel {
  readonly nodes = new Map<string, GraphPropertyBag>();
  readonly edges = new Map<string, Map<string, { weight: number; properties: GraphPropertyBag }>>();
  revision = 0;

  addNode(label: string, properties: GraphPropertyBag = {}): number {
    this.nodes.set(label, { ...(this.nodes.get(label) ?? {}), ...properties });
    return ++this.revision;
  }

  addEdge(left: string, right: string, weight: number, properties: GraphPropertyBag = {}): number {
    if (!this.nodes.has(left)) this.nodes.set(left, {});
    if (!this.nodes.has(right)) this.nodes.set(right, {});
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

  removeEdge(left: string, right: string): number | undefined {
    if (!this.hasEdge(left, right)) return undefined;
    if (this.edges.get(left)?.delete(right) !== true) this.edges.get(right)?.delete(left);
    return ++this.revision;
  }

  removeNode(label: string): number | undefined {
    if (!this.nodes.delete(label)) return undefined;
    this.edges.delete(label);
    for (const neighbors of this.edges.values()) neighbors.delete(label);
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
      graphProperties: {},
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

async function replay(owner: WorkerGraph, model: OrderedModel, repr: GraphRepr, bytes: readonly number[]): Promise<void> {
  for (let step = 0; step < bytes.length; step++) {
    const byte = bytes[step];
    const left = labels[(byte >>> 2) % labels.length];
    const right = labels[(byte >>> 5) % labels.length];
    if (byte % 8 === 0) {
      const properties = { mark: `${step % 13}` };
      assert.equal(await owner.addNode(left, properties), model.addNode(left, properties));
    } else if (byte % 8 === 1) {
      const weight = (byte >>> 1) % 5;
      const properties = { tag: `${step % 17}` };
      assert.equal(await owner.addEdge(left, right, weight, properties), model.addEdge(left, right, weight, properties));
    } else if (byte % 8 === 2) {
      const expected = model.removeNode(left);
      if (expected === undefined) await assert.rejects(owner.removeNode(left), /Node not found/);
      else assert.equal(await owner.removeNode(left), expected);
    } else if (byte % 8 === 3) {
      const expected = model.removeEdge(left, right);
      if (expected === undefined) await assert.rejects(owner.removeEdge(left, right), /Edge not found/);
      else assert.equal(await owner.removeEdge(left, right), expected);
    } else if (byte % 8 === 4) {
      assert.equal(await owner.hasNode(left), model.hasNode(left));
    } else if (byte % 8 === 5) {
      assert.equal(await owner.hasEdge(left, right), model.hasEdge(left, right));
    } else if (byte % 8 === 6) {
      const expected = model.edgeWeight(left, right);
      if (expected === undefined) await assert.rejects(owner.edgeWeight(left, right), /Edge not found/);
      else assert.equal(await owner.edgeWeight(left, right), expected);
    } else {
      assert.deepEqual(await owner.snapshot(), model.snapshot(repr));
    }
  }
  assert.deepEqual(await owner.snapshot(), model.snapshot(repr));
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

for (const repr of [GraphRepr.ADJACENCY_LIST, GraphRepr.ADJACENCY_MATRIX]) {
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
        assert.equal(await owner.removeNode("A"), model.removeNode("A"));
        assert.deepEqual(await owner.snapshot(), model.snapshot(repr));
        assert.equal(await owner.hasNode("A"), false);
      } finally {
        await owner.close();
      }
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
