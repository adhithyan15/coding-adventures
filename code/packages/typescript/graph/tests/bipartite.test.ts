import assert from "node:assert/strict";
import { test } from "node:test";
import { Graph, GraphRepr, isBipartite } from "../src/index.js";

const reprs = [GraphRepr.ADJACENCY_LIST, GraphRepr.ADJACENCY_MATRIX] as const;
type Edge = readonly [number, number, number];

// Test-owned unordered edge model. Its oracle enumerates assignments, without
// calling Graph traversal or reusing the production queue.
class Model {
  readonly nodes = new Set<number>();
  readonly edges = new Map<string, Edge>();

  static key(a: number, b: number): string {
    return [Math.min(a, b), Math.max(a, b)].join(":");
  }

  add(a: number, b: number, weight: number): void {
    this.nodes.add(a);
    this.nodes.add(b);
    this.edges.set(Model.key(a, b), [a, b, weight]);
  }

  removeNode(node: number): void {
    this.nodes.delete(node);
    for (const [key, [a, b]] of this.edges) {
      if (a === node || b === node) this.edges.delete(key);
    }
  }

  expected(): boolean {
    const nodes = [...this.nodes];
    for (let mask = 0; mask < 1 << nodes.length; mask++) {
      const color = new Map(nodes.map((node, i) => [node, (mask >>> i) & 1]));
      if ([...this.edges.values()].every(([a, b]) => color.get(a) !== color.get(b))) {
        return true;
      }
    }
    return false;
  }
}

function accepts(model: Model, answer: boolean): boolean {
  return answer === model.expected();
}

function check(graph: Graph<number>, model: Model, context: string): void {
  const before = graph.nodes();
  const adjacency = new Map([...before].map((node) => [node, graph.neighborsWeighted(node)]));
  assert.equal(accepts(model, isBipartite(graph)), true, context);
  assert.deepEqual(graph.nodes(), before, context + ": nodes changed");
  for (const node of before) {
    assert.deepEqual(graph.neighborsWeighted(node), adjacency.get(node), context + ": edges changed");
  }
}

test("K5 finite masks, both registrations and representations", () => {
  const pairs: Array<readonly [number, number]> = [];
  for (let a = 0; a < 5; a++) for (let b = a + 1; b < 5; b++) pairs.push([a, b]);
  for (let mask = 0; mask < 1024; mask++) {
    const model = new Model();
    for (let i = 0; i < 5; i++) model.nodes.add(i);
    for (let i = 0; i < pairs.length; i++) {
      if (mask & (1 << i)) model.add(pairs[i][0], pairs[i][1], i & 1 ? 0 : 2);
    }
    for (const repr of reprs) {
      for (const order of [[0, 1, 2, 3, 4], [4, 3, 2, 1, 0]]) {
        const graph = new Graph<number>(repr);
        for (const node of order) graph.addNode(node);
        for (const [a, b, weight] of model.edges.values()) graph.addEdge(a, b, weight);
        check(graph, model, "mask=" + mask + " repr=" + repr + " order=" + order[0]);
      }
    }
  }
});

function replay(seed: number, steps: number, repr: GraphRepr): void {
  const graph = new Graph<number>(repr);
  const model = new Model();
  let state = (seed + 1) >>> 0;
  function next(): number {
    state ^= state << 13;
    state ^= state >>> 17;
    state ^= state << 5;
    return state >>> 0;
  }
  for (let step = 0; step < steps; step++) {
    const action = next() % 4;
    const a = next() % 5;
    const b = next() % 5;
    if (action === 0) {
      graph.addNode(a);
      model.nodes.add(a);
    } else if (action === 1) {
      if (model.nodes.has(a)) {
        graph.removeNode(a);
        model.removeNode(a);
      }
    } else if (action === 2) {
      const weight = next() & 1 ? 0 : 3;
      graph.addEdge(a, b, weight);
      model.add(a, b, weight);
    } else if (model.edges.has(Model.key(a, b))) {
      graph.removeEdge(a, b);
      model.edges.delete(Model.key(a, b));
    }
    check(graph, model, "seed=" + seed + " step=" + step + " repr=" + repr);
  }
}

test("seeded replay and same-predicate fabricated negatives", () => {
  for (const repr of reprs) for (let seed = 0; seed < 128; seed++) replay(seed, 24, repr);
  const path = new Model();
  path.add(0, 1, 0);
  const odd = new Model();
  odd.add(0, 1, 0);
  odd.add(1, 2, 2);
  odd.add(2, 0, 0);
  assert.equal(accepts(path, false), false, "fabricated extra-cycle outcome");
  assert.equal(accepts(odd, true), false, "fabricated stale/skipped-cycle outcome");
  assert.equal(accepts(path, true), true);
  assert.equal(accepts(odd, false), true);
});

test("replayable Uint8Array byte corpus", () => {
  const selected = process.env.BIPARTITE_FUZZ_SEED;
  const parsed = selected === undefined ? undefined : Number(selected);
  if (parsed !== undefined && (!Number.isInteger(parsed) || parsed < 0 || parsed > 255)) {
    throw new Error("BIPARTITE_FUZZ_SEED must be an integer from 0 to 255");
  }
  const seeds = parsed === undefined ? Array.from({ length: 256 }, (_, seed) => seed) : [parsed];
  for (const seed of seeds) {
    const bytes = new Uint8Array(16);
    let state = seed + 1;
    for (let i = 0; i < bytes.length; i++) {
      state = (state * 73 + 41) & 255;
      bytes[i] = state;
    }
    for (const repr of reprs) {
      const graph = new Graph<number>(repr);
      const model = new Model();
      for (let step = 0; step < bytes.length; step++) {
        const byte = bytes[step];
        const action = byte & 3;
        const a = (byte >>> 2) % 5;
        const b = (byte >>> 5) % 5;
        if (action === 0) {
          graph.addNode(a);
          model.nodes.add(a);
        } else if (action === 1) {
          if (model.nodes.has(a)) {
            graph.removeNode(a);
            model.removeNode(a);
          }
        } else if (action === 2) {
          const weight = byte & 16 ? 0 : 3;
          graph.addEdge(a, b, weight);
          model.add(a, b, weight);
        } else if (model.edges.has(Model.key(a, b))) {
          graph.removeEdge(a, b);
          model.edges.delete(Model.key(a, b));
        }
        check(graph, model, "byte seed=" + seed + " step=" + step + " repr=" + repr);
      }
    }
  }
});

test("SameValueZero labels, disconnected loops, zero and deletion", () => {
  for (const repr of reprs) {
    const first = { toString: () => "same" };
    const second = { toString: () => "same" };
    const graph = new Graph<unknown>(repr);
    graph.addNode("");
    graph.addNode(undefined);
    graph.addNode(null);
    const symbol = Symbol("same");
    graph.addNode(symbol);
    graph.addEdge(first, second, 0);
    graph.addEdge(NaN, first, 2);
    graph.addEdge(second, -0, 0);
    assert.equal(graph.hasNode(+0), true);
    assert.equal(isBipartite(graph), true);
    graph.addEdge(NaN, second, 0);
    assert.equal(isBipartite(graph), false, "odd cycle with distinct equal-display objects");
    graph.removeEdge(NaN, second);
    assert.equal(isBipartite(graph), true);
    graph.addEdge(null, null, 0);
    assert.equal(isBipartite(graph), false, "self-loop in another component");
    graph.removeEdge(null, null);
    assert.equal(isBipartite(graph), true);
    graph.addEdge(first, second, 0);
    assert.equal(isBipartite(graph), true);
  }
});

test("12,000-node list path avoids recursion", () => {
  const graph = new Graph<number>(GraphRepr.ADJACENCY_LIST);
  for (let node = 0; node < 12_000; node++) {
    graph.addEdge(node, node + 1, node & 1 ? 0 : 1);
  }
  assert.equal(isBipartite(graph), true);
  graph.addEdge(0, 2, 0);
  assert.equal(isBipartite(graph), false);
});
