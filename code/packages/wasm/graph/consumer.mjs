import assert from 'node:assert/strict';
import { createRequire } from 'node:module';

const require = createRequire(import.meta.url);
const { WasmGraph } = require('./pkg/graph_wasm.js');

for (const repr of ['adjacency_list', 'adjacency_matrix']) {
  const graph = WasmGraph.withRepresentation(repr);
  graph.addNode('z');
  graph.addNode('b');
  graph.addNode('a');
  graph.addEdge('z', 'a', 0);
  graph.addEdge('b', 'b', 1);
  assert.deepEqual(JSON.parse(graph.edgesJson()), [['a', 'z', 0], ['b', 'b', 1]]);
}

console.log('Actual graph-wasm Node edge consumer passed (list and matrix)');
