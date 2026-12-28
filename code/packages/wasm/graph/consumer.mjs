import assert from 'node:assert/strict';
import { createRequire } from 'node:module';

const require = createRequire(import.meta.url);
const { WasmGraph } = require('./pkg/graph_wasm.js');

for (const repr of ['adjacency_list', 'adjacency_matrix']) {
  const edges = WasmGraph.withRepresentation(repr);
  edges.addEdge('z', 'a', 0);
  edges.addEdge('b', 'b', 1);
  assert.deepEqual(JSON.parse(edges.edgesJson()), [['a', 'z', 0], ['b', 'b', 1]]);

  const overflow = WasmGraph.withRepresentation(repr);
  overflow.addEdge('s', 'a', Number.MAX_VALUE);
  overflow.addEdge('a', 't', Number.MAX_VALUE);
  assert.deepEqual(overflow.tryShortestPath('s', 't'), [], 'checked API retains the overflow empty-array result');
  assert.throws(() => overflow.tryShortestPathWithOverflow('s', 't'), /all routes from s to t overflow f64 distance/);
  assert.deepEqual(overflow.shortestPath('s', 't'), [], 'legacy API keeps empty-array error fallback');

  const invalid = WasmGraph.withRepresentation(repr);
  invalid.addEdge('s', 't', -1);
  assert.throws(() => invalid.tryShortestPath('s', 't'), /invalid shortest-path weight on edge s -- t/);
  assert.deepEqual(invalid.shortestPath('s', 't'), [], 'legacy API maps invalid weight to []');

  const disconnected = WasmGraph.withRepresentation(repr);
  disconnected.addEdge('s', 'x', 3);
  disconnected.addEdge('t', 'y', 4);
  assert.deepEqual(disconnected.tryShortestPathWithOverflow('s', 't'), [], 'true disconnection is a successful empty path');

  const alternate = WasmGraph.withRepresentation(repr);
  alternate.addEdge('s', 'a', Number.MAX_VALUE);
  alternate.addEdge('a', 't', Number.MAX_VALUE);
  alternate.addEdge('s', 'b', 7);
  alternate.addEdge('b', 't', 9);
  assert.deepEqual(alternate.tryShortestPathWithOverflow('s', 't'), ['s', 'b', 't']);
}

console.log('Actual graph-wasm Node consumer checks passed (list and matrix)');
