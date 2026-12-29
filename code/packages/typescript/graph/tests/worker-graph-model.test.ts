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
    if (byte % 3 === 0) {
      const properties = { mark: `${step % 13}` };
      assert.equal(await owner.addNode(left, properties), model.addNode(left, properties));
    } else if (byte % 3 === 1) {
      const weight = (byte >>> 1) % 5;
      const properties = { tag: `${step % 17}` };
      assert.equal(await owner.addEdge(left, right, weight, properties), model.addEdge(left, right, weight, properties));
    } else {
      assert.deepEqual(await owner.snapshot(), model.snapshot(repr));
    }
  }
  assert.deepEqual(await owner.snapshot(), model.snapshot(repr));
}

for (const repr of [GraphRepr.ADJACENCY_LIST, GraphRepr.ADJACENCY_MATRIX]) {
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
