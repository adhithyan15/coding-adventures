import assert from "node:assert/strict";
import { describe, test } from "node:test";
import {
  bfs,
  bfsIterator,
  dfs,
  dfsIterator,
  Graph,
  GraphRepr,
} from "../src/index.js";

const representations = [GraphRepr.ADJACENCY_LIST, GraphRepr.ADJACENCY_MATRIX];

// This model owns vertex and canonical edge identities. It never asks Graph
// for nodes, edges or neighbors, so a representation bug cannot teach the
// expected traversal about its own incorrect topology.
type Model = { nodes: Set<number>; edges: Set<string> };

function edgeKey(left: number, right: number): string {
  return left <= right ? `${left},${right}` : `${right},${left}`;
}

function modelNeighbors(model: Model, node: number): number[] {
  return [...model.nodes]
    .filter((other) => model.edges.has(edgeKey(node, other)))
    .sort((left, right) => left - right);
}

function referenceBfs(model: Model, start: number): number[] {
  const result: number[] = [];
  const seen = new Set([start]);
  const queue = [start];
  while (queue.length > 0) {
    const node = queue.shift()!;
    result.push(node);
    for (const other of modelNeighbors(model, node)) {
      if (!seen.has(other)) {
        seen.add(other);
        queue.push(other);
      }
    }
  }
  return result;
}

function referenceDfs(model: Model, start: number): number[] {
  const result: number[] = [];
  const seen = new Set<number>();
  const stack = [start];
  while (stack.length > 0) {
    const node = stack.pop()!;
    if (seen.has(node)) continue;
    seen.add(node);
    result.push(node);
    for (const other of modelNeighbors(model, node).reverse()) {
      if (!seen.has(other)) stack.push(other);
    }
  }
  return result;
}

function matchesModel(
  actual: readonly number[],
  model: Model,
  start: number,
  order: "bfs" | "dfs"
): boolean {
  const expected = order === "bfs" ? referenceBfs(model, start) : referenceDfs(model, start);
  return actual.length === expected.length && actual.every((node, i) => node === expected[i]);
}

function graphFromModel(model: Model, repr: GraphRepr): Graph<number> {
  const graph = new Graph<number>(repr);
  for (const node of model.nodes) graph.addNode(node);
  for (const key of model.edges) {
    const [left, right] = key.split(",").map(Number);
    graph.addEdge(left, right, 0);
  }
  return graph;
}

function slots(size: number): Array<readonly [number, number]> {
  const result: Array<readonly [number, number]> = [];
  for (let left = 0; left < size; left++) {
    for (let right = left; right < size; right++) result.push([left, right]);
  }
  return result;
}

describe("lazy traversal iterators", () => {
  for (const repr of representations) {
    test(`${repr}: direct order, isolation, identity and error bounds`, () => {
      const empty = new Graph<unknown>(repr);
      assert.throws(() => bfsIterator(empty, "absent"), /Node not found: absent/);
      assert.throws(() => dfsIterator(empty, "absent"), /Node not found: absent/);

      const graph = new Graph<string>(repr);
      graph.addEdge("A", "B", 0);
      graph.addEdge("A", "C", 1);
      graph.addEdge("B", "D", 2);
      graph.addEdge("C", "D", 3);
      graph.addEdge("D", "D", 0);
      graph.addNode("isolated");

      const breadth = bfsIterator(graph, "A");
      const depth = dfsIterator(graph, "A");
      assert.deepEqual(breadth.next(), { value: "A", done: false });
      assert.deepEqual(depth.next(), { value: "A", done: false });
      graph.removeNode("B");
      graph.removeEdge("A", "C");
      graph.addEdge("A", "new");
      graph.setGraphProperty("changed", true);
      assert.deepEqual(["A", ...breadth], ["A", "B", "C", "D"]);
      assert.deepEqual(["A", ...depth], ["A", "B", "D", "C"]);
      assert.deepEqual([...breadth], []);
      assert.deepEqual([...depth], []);
      assert.deepEqual([...bfsIterator(graph, "A")], bfs(graph, "A"));
      assert.deepEqual([...dfsIterator(graph, "A")], dfs(graph, "A"));

      const isolated = bfsIterator(graph, "isolated");
      graph.removeNode("isolated");
      assert.deepEqual([...isolated], ["isolated"]);
      assert.throws(() => bfsIterator(graph, "isolated"), /Node not found/);

      const object = { value: 1 };
      const sameShape = { value: 1 };
      const symbol = Symbol("node");
      const keys = new Graph<unknown>(repr);
      keys.addEdge(0, false, 0);
      keys.addEdge(0, "", 0);
      keys.addEdge(0, object, 0);
      keys.addEdge(0, sameShape, 0);
      keys.addEdge(0, symbol, 0);
      assert.deepEqual([...bfsIterator(keys, 0)], bfs(keys, 0));
      assert.deepEqual([...dfsIterator(keys, 0)], dfs(keys, 0));
      for (const iterator of [bfsIterator(keys, 0), dfsIterator(keys, 0)]) {
        const values = [...iterator];
        assert.equal(values.length, 6);
        assert.deepEqual(new Set(values), new Set([0, false, "", object, sameShape, symbol]));
      }
    });

    test(`${repr}: all 1,099 loop-inclusive small graph masks`, () => {
      let checked = 0;
      for (let size = 0; size <= 4; size++) {
        const possible = slots(size);
        for (let mask = 0; mask < 1 << possible.length; mask++) {
          const model: Model = {
            nodes: new Set(Array.from({ length: size }, (_, index) => index)),
            edges: new Set(),
          };
          for (let bit = 0; bit < possible.length; bit++) {
            if ((mask & (1 << bit)) !== 0) {
              const [left, right] = possible[bit];
              model.edges.add(edgeKey(left, right));
            }
          }
          const graph = graphFromModel(model, repr);
          if (size === 0) {
            assert.throws(() => bfsIterator(graph, 0), /Node not found/);
            assert.throws(() => dfsIterator(graph, 0), /Node not found/);
          } else {
            for (let start = 0; start < size; start++) {
              assert.equal(matchesModel([...bfsIterator(graph, start)], model, start, "bfs"), true);
              assert.equal(matchesModel([...dfsIterator(graph, start)], model, start, "dfs"), true);
            }
          }
          checked++;
        }
      }
      assert.equal(checked, 1099);
    });

    test(`${repr}: 32 seeded 128-step mutation histories and wrong answer`, () => {
      assert.equal(matchesModel([99], { nodes: new Set([0]), edges: new Set() }, 0, "bfs"), false);
      for (let seed = 1; seed <= 32; seed++) {
        let state = seed;
        const draw = (bound: number): number => {
          state = (Math.imul(state, 1664525) + 1013904223) >>> 0;
          return state % bound;
        };
        const model: Model = { nodes: new Set([0, 1, 2, 3]), edges: new Set() };
        const graph = graphFromModel(model, repr);
        for (let step = 0; step < 128; step++) {
          const left = draw(4);
          const right = draw(4);
          const key = edgeKey(left, right);
          if (draw(3) === 0) {
            if (model.edges.delete(key)) graph.removeEdge(left, right);
          } else {
            model.edges.add(key);
            graph.addEdge(left, right, draw(3));
          }
          const start = draw(4);
          const before: Model = { nodes: new Set(model.nodes), edges: new Set(model.edges) };
          const breadth = bfsIterator(graph, start);
          const depth = dfsIterator(graph, start);
          // Change the live topology after capture, then restore it for the
          // next history step. Neither iterator may observe the temporary
          // deletion/insertion, even before its first next() call.
          if (model.edges.has(key)) {
            graph.removeEdge(left, right);
            graph.addEdge(left, right, 0);
          } else {
            graph.addEdge(left, right, 0);
            graph.removeEdge(left, right);
          }
          graph.setGraphProperty("step", step);
          assert.equal(matchesModel([...breadth], before, start, "bfs"), true);
          assert.equal(matchesModel([...depth], before, start, "dfs"), true);
        }
      }
    });
  }

  test("indexed BFS consumes a 12,000-edge path without recursion", () => {
    const graph = new Graph<number>(GraphRepr.ADJACENCY_LIST);
    for (let index = 0; index < 12_000; index++) graph.addEdge(index, index + 1);
    const iterator = bfsIterator(graph, 0);
    let count = 0;
    for (const node of iterator) {
      assert.equal(node, count);
      count++;
    }
    assert.equal(count, 12_001);
  });
});
