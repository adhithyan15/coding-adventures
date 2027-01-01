# @coding-adventures/graph

An undirected weighted graph for TypeScript with two interchangeable internal
representations:

- `GraphRepr.ADJACENCY_LIST` for sparse graphs
- `GraphRepr.ADJACENCY_MATRIX` for dense graphs

The package exposes one generic `Graph<T>` class plus pure algorithm helpers:

- `bfs`
- `bfsIterator`
- `dfs`
- `dfsIterator`
- `isConnected`
- `connectedComponents`
- `hasCycle`
- `shortestPath`
- `minimumSpanningTree`

Graphs also support portable graph, node, and edge property bags. Edge weights are
available as the canonical `weight` edge property, so higher-level packages can treat
weighted graphs, labeled graphs, visualizers, and neural graph builders as the same
topology-plus-metadata model.

## Example

```ts
import {
  Graph,
  GraphRepr,
  shortestPath,
} from "@coding-adventures/graph";

const graph = new Graph<string>(GraphRepr.ADJACENCY_LIST);
graph.addNode("London", { kind: "city" });
graph.addEdge("London", "Paris", 300, { route: "train" });
graph.addEdge("Paris", "Berlin", 878);
graph.addEdge("London", "Amsterdam", 520);
graph.addEdge("Amsterdam", "Berlin", 655);

console.log(graph.edgeProperties("Paris", "London"));
// { route: "train", weight: 300 }

console.log(shortestPath(graph, "London", "Berlin"));
// ["London", "Amsterdam", "Berlin"]
```

## Traversal iterators

`bfsIterator(graph, start)` and `dfsIterator(graph, start)` are one-pass
iterators with the same order as the eager `bfs` and `dfs` arrays. They capture
all nodes and adjacency when constructed, then yield one node per `next()`.
Later edits to the mutable graph do not change an existing iterator. A missing
start throws immediately at construction. For example:

```ts
import { bfsIterator, dfsIterator, Graph } from "@coding-adventures/graph";

const graph = new Graph<string>();
graph.addEdge("A", "B", 0);
graph.addEdge("A", "C");
const traversal = bfsIterator(graph, "A");
graph.removeNode("B");
console.log([...traversal]); // ["A", "B", "C"] from the original snapshot
console.log([...dfsIterator(graph, "A")]); // ["A", "C"] from the new graph
```

Snapshot construction uses O(V+E) space and scans O(V+E) list entries or
O(V²) matrix cells before the first yield. Neighbor sorting then uses
O(sum d(v) log(d(v)+1)) comparisons. The BFS queue uses an array index instead
of `shift()`. In a source checkout, run
`node scripts/benchmark-iterator-queue.mjs` to measure that choice on fixed
queue sizes. Its local timings are a queue microbenchmark, not a
general graph or CPU-cache performance guarantee. These iterators are for
ordinary `Graph<T>`; the opt-in worker owner below has its own atomic reads.

## Notes

### Node worker owner prototype

`@coding-adventures/graph/worker` exports an opt-in `WorkerGraph` for
message-passing ownership. One Node worker holds a `Graph<string>`; callers
receive promises and detached plain snapshots. This is a narrow string-label,
finite-scalar-property protocol, not a shared-memory `Graph<T>` or a browser
worker API.

```ts
import { WorkerGraph } from "@coding-adventures/graph/worker";

const owner = new WorkerGraph();
try {
  await owner.addNode("London", { kind: "city" });
  await owner.addEdge("London", "Paris", 0, { route: "train" });
  console.log(await owner.hasEdge("Paris", "London")); // true
  console.log(await owner.edgeWeight("London", "Paris")); // 0
  console.log(await owner.neighbors("London")); // ["Paris"]
  console.log(await owner.neighborsWeighted("London")); // [["Paris", 0]]
  console.log(await owner.degree("London")); // 1
  console.log(await owner.bfs("London")); // ["London", "Paris"]
  console.log(await owner.dfs("London")); // ["London", "Paris"]
  await owner.setGraphProperty("region", "Europe");
  await owner.setNodeProperty("London", "kind", "capital");
  await owner.setEdgeProperty("Paris", "London", "weight", 2);
  console.log(await owner.edgeProperties("London", "Paris"));
  await owner.removeEdgeProperty("London", "Paris", "weight"); // resets to 1
  console.log(await owner.nodeProperties("London"));
  await owner.removeNodeProperty("London", "kind");
  console.log(await owner.graphProperties());
  await owner.removeGraphProperty("region");
  console.log((await owner.snapshot()).edges);
  await owner.removeEdge("Paris", "London");
  await owner.removeNode("London");
} finally {
  await owner.close();
}
```

Each successful write resolves to its revision. Snapshots include the
revision, representation, ordered nodes and edges, and copied property bags.
`hasNode` and `hasEdge` resolve to booleans; `edgeWeight` resolves to a stored
weight or rejects for a missing edge. Reads leave the revision alone. Successful
`removeNode` and `removeEdge` calls advance it, while missing deletions reject
without changing state. See [`DT00I`](../../../specs/DT00I-typescript-graph-worker-primitives.md)
for this bounded extension.
Graph, node, and edge property reads return detached bags. Setters and removers
advance revision after success, including removing a missing property key from
an existing target. Property keys must be strings other than `__proto__`,
`constructor`, or `prototype`; values are finite scalar strings, numbers,
booleans, or null. Setting edge `weight` requires a nonnegative finite number;
removing it resets canonical weight to 1. See
[`DT00J`](../../../specs/DT00J-typescript-graph-worker-properties.md).
Adjacency reads return detached arrays (`neighborsWeighted` returns detached
label/weight entry pairs) and do not advance revision. Their order follows the
selected representation: list insertion order or matrix node registration
order. Zero-weight edges remain present and a self-loop counts once. See
[`DT00K`](../../../specs/DT00K-typescript-graph-worker-neighbor-reads.md).
`bfs` and `dfs` each run as one read request in the worker and return detached
string arrays without advancing revision. They match the ordinary graph
algorithms' sorted-neighbor order for each representation. Distinct labels
that collate equally retain the representation's neighbor iteration order.
See [`DT00L`](../../../specs/DT00L-typescript-graph-worker-traversal-reads.md).
Queued requests complete before orderly close. Rejected inputs do not reach
the worker. The protocol and its limits are specified in
[`DT00H`](../../../specs/DT00H-typescript-graph-worker-owner.md).

- Edges are undirected, so adding `A`-`B` also creates `B`-`A`.
- Nodes are generic and may be strings, numbers, tuples, or object references.
- The graph stores isolated nodes as well as connected ones.
- Property bags are copied on read so callers cannot accidentally mutate the graph.
