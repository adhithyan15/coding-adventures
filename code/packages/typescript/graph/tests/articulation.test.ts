import assert from "node:assert/strict";
import { describe, test as it } from "node:test";
import { articulationPoints, Graph, GraphRepr } from "../src/index.js";

const representations = [GraphRepr.ADJACENCY_LIST, GraphRepr.ADJACENCY_MATRIX] as const;
const pairs: Array<readonly [number, number]> = [];
for (let left = 0; left < 5; left++) {
  for (let right = left + 1; right < 5; right++) pairs.push([left, right]);
}
const edgeKey = (left: number, right: number): string =>
  `${Math.min(left, right)}:${Math.max(left, right)}`;

function components(nodes: ReadonlySet<number>, edges: ReadonlySet<string>, removed?: number): number {
  const unseen = new Set([...nodes].filter((node) => node !== removed));
  let count = 0;
  while (unseen.size > 0) {
    count++;
    const start = unseen.values().next().value as number;
    unseen.delete(start);
    const queue = [start];
    for (let head = 0; head < queue.length; head++) {
      for (const other of [...unseen]) {
        if (edges.has(edgeKey(queue[head], other))) {
          unseen.delete(other);
          queue.push(other);
        }
      }
    }
  }
  return count;
}
function expectedCuts(nodes: ReadonlySet<number>, edges: ReadonlySet<string>): Set<number> {
  const baseline = components(nodes, edges);
  return new Set([...nodes].filter((node) => components(nodes, edges, node) > baseline));
}
function accepts(actual: ReadonlySet<number>, expected: ReadonlySet<number>, nodes: ReadonlySet<number>): boolean {
  return actual.size === expected.size &&
    [...actual].every((node) => nodes.has(node) && expected.has(node));
}
function assertModel(graph: Graph<number>, nodes: ReadonlySet<number>, edges: ReadonlySet<string>, context: string): void {
  const expected = expectedCuts(nodes, edges);
  const actual = articulationPoints(graph);
  assert.ok(accepts(actual, expected, nodes), `${context}: cuts=${[...actual]} expected=${[...expected]}`);
}
function next(seed: number): number {
  seed ^= seed << 13;
  seed ^= seed >>> 17;
  seed ^= seed << 5;
  return seed >>> 0;
}

describe("articulationPoints", () => {
  for (const repr of representations) {
    it(`matches independent vertex-deletion oracle over all five-node masks: ${repr}`, () => {
      for (const reverse of [false, true]) {
        for (let mask = 0; mask < 1 << pairs.length; mask++) {
          const graph = new Graph<number>(repr);
          const nodes = new Set([0, 1, 2, 3, 4]);
          for (const node of reverse ? [4, 3, 2, 1, 0] : nodes) graph.addNode(node);
          const edges = new Set<string>();
          for (let index = 0; index < pairs.length; index++) {
            if ((mask & (1 << index)) === 0) continue;
            const [left, right] = pairs[index];
            graph.addEdge(left, right, index % 2 === 0 ? 0 : 2);
            edges.add(edgeKey(left, right));
          }
          assertModel(graph, nodes, edges, `repr=${repr} reverse=${reverse} mask=${mask}`);
        }
      }
    });
    it(`replays deterministic add/remove/node histories and rejects in-domain mutants: ${repr}`, () => {
      const selected = process.env.GRAPH_ARTICULATION_SEED;
      const seeds = selected === undefined ? Array.from({ length: 256 }, (_, index) => index) : [Number(selected)];
      for (const seedByte of seeds) {
        assert.ok(Number.isInteger(seedByte) && seedByte >= 0 && seedByte < 256);
        let seed = seedByte + 0x9e3779b9;
        const graph = new Graph<number>(repr);
        const nodes = new Set([0, 1, 2, 3]);
        const edges = new Set<string>();
        for (const node of nodes) graph.addNode(node);
        for (let step = 0; step < 32; step++) {
          seed = next(seed);
          const action = seed % 4;
          const left = (seed >>> 5) % 4;
          const right = (seed >>> 9) % 4;
          if (action === 0) {
            if (!nodes.has(left)) { nodes.add(left); graph.addNode(left); }
          } else if (action === 1) {
            if (nodes.has(left)) {
              nodes.delete(left);
              graph.removeNode(left);
              for (const key of [...edges]) {
                const [a, b] = key.split(":").map(Number);
                if (a === left || b === left) edges.delete(key);
              }
            }
          } else if (nodes.has(left) && nodes.has(right)) {
            const key = edgeKey(left, right);
            if (action === 2) {
              edges.add(key);
              graph.addEdge(left, right, step % 2 === 0 ? 0 : 5);
            } else if (edges.has(key)) {
              edges.delete(key);
              graph.removeEdge(left, right);
            }
          }
          assertModel(graph, nodes, edges, `repr=${repr} seed=${seedByte} step=${step}`);
        }
      }
      const path = new Set([0, 1, 2]);
      const edges = new Set([edgeKey(0, 1), edgeKey(1, 2)]);
      const expected = expectedCuts(path, edges);
      assert.equal(accepts(expected, expected, path), true);
      assert.equal(accepts(new Set(), expected, path), false, "skipped cut rejected");
      assert.equal(accepts(new Set([0, 1]), expected, path), false, "stale cut rejected");
    });
    it(`handles roots, zero weights, loops, deletion and independent results: ${repr}`, () => {
      const graph = new Graph<number>(repr);
      for (const node of [0, 1, 2, 3]) graph.addNode(node);
      graph.addEdge(0, 1, 0);
      graph.addEdge(0, 2, 0);
      graph.addEdge(0, 0, 0);
      assert.deepEqual([...articulationPoints(graph)], [0]);
      const detached = articulationPoints(graph) as Set<number>;
      detached.clear();
      assert.deepEqual([...articulationPoints(graph)], [0]);
      graph.addEdge(1, 2);
      assert.equal(articulationPoints(graph).size, 0);
      graph.removeEdge(1, 2);
      assert.deepEqual([...articulationPoints(graph)], [0]);
      graph.removeNode(2);
      graph.addNode(2);
      assert.equal(articulationPoints(graph).size, 0);
    });

    it(`keeps equal-display objects and nullish/NaN labels distinct: ${repr}`, () => {
      const a = { label: "same" };
      const b = { label: "same" };
      const middle = { label: "middle" };
      const graph = new Graph<object>(repr);
      graph.addEdge(a, middle);
      graph.addEdge(middle, b);
      const cuts = articulationPoints(graph);
      assert.equal(cuts.size, 1);
      assert.equal(cuts.has(middle), true);
      assert.equal(cuts.has(a), false);
      assert.equal(cuts.has(b), false);

      const nullish = new Graph<number | null | undefined>(repr);
      nullish.addEdge(undefined, null, 0);
      nullish.addEdge(null, Number.NaN, 0);
      assert.equal(articulationPoints(nullish).has(null), true);
      assert.equal(articulationPoints(nullish).size, 1);
      nullish.addEdge(Number.NaN, -0);
      assert.equal(articulationPoints(nullish).has(Number.NaN), true);
    });
  }

  it("fuzzes 256 replayable byte seeds through the independent oracle", () => {
    const selected = process.env.GRAPH_ARTICULATION_FUZZ_SEED;
    const seeds = selected === undefined ? Array.from({ length: 256 }, (_, index) => index) : [Number(selected)];
    for (const repr of representations) {
      for (const seedByte of seeds) {
        assert.ok(Number.isInteger(seedByte) && seedByte >= 0 && seedByte < 256);
        let state = seedByte + 0x6d2b79f5;
        const corpus = new Uint8Array(16);
        for (let index = 0; index < corpus.length; index++) {
          state = next(state);
          corpus[index] = state & 0xff;
        }
        const graph = new Graph<number>(repr);
        const nodes = new Set([0, 1, 2, 3, 4]);
        const edges = new Set<string>();
        for (const node of nodes) graph.addNode(node);
        for (let step = 0; step < corpus.length; step++) {
          const byte = corpus[step];
          const [left, right] = pairs[byte % pairs.length];
          const key = edgeKey(left, right);
          if ((byte & 1) === 0) {
            graph.addEdge(left, right, (byte & 2) === 0 ? 0 : 5);
            edges.add(key);
          } else if (edges.has(key)) {
            graph.removeEdge(left, right);
            edges.delete(key);
          }
          assertModel(graph, nodes, edges, `fuzz repr=${repr} seed=${seedByte} step=${step}`);
        }
      }
    }
  });

  it("traverses a 12,000-node list chain without call-stack recursion", () => {
    const graph = new Graph<number>(GraphRepr.ADJACENCY_LIST);
    for (let node = 0; node < 11_999; node++) graph.addEdge(node, node + 1);
    const cuts = articulationPoints(graph);
    assert.equal(cuts.size, 11_998);
    assert.equal(cuts.has(0), false);
    assert.equal(cuts.has(11_999), false);
    assert.equal(cuts.has(6_000), true);
  });
});
