# @coding-adventures/directed-graph

A directed graph library with weighted directed edges, graph/node/edge metadata, topological sort, cycle detection, transitive closure, strongly connected components, condensation DAGs, and parallel execution level computation. Built for use in build systems, dependency resolution, task scheduling, and graph-defined neural-network runtimes.

## Where it fits in the stack

This package provides the graph data structure that underpins dependency resolution across the coding-adventures project. Any package that needs to reason about "what depends on what" -- build ordering, incremental rebuilds, parallel execution planning -- uses this library.

This is the TypeScript port of the Python `coding-adventures-directed-graph` package.

## Installation

```bash
npm install @coding-adventures/directed-graph
```

For development:

```bash
npm install
```

## Quick Start

```typescript
import { Graph } from "@coding-adventures/directed-graph";

// Build a dependency graph
const g = new Graph();
g.addEdge("compile", "parse");     // compile depends on parse
g.addEdge("compile", "typecheck"); // compile depends on typecheck
g.addEdge("link", "compile");      // link depends on compile
g.addEdge("package", "link");      // package depends on link
g.setNodeProperty("compile", "kind", "task");
g.setEdgeProperty("link", "compile", "weight", 2.0);

// Get a valid build order
console.log(g.topologicalSort());
// ['parse', 'typecheck', 'compile', 'link', 'package']

// Find what can run in parallel
console.log(g.independentGroups());
// [['parse', 'typecheck'], ['compile'], ['link'], ['package']]

// What's affected if we change 'parse'?
console.log(g.affectedNodes(new Set(["parse"])));
// Set { 'parse', 'compile', 'link', 'package' }
```

## API Reference

### Graph

#### Core Methods

| Method | Description |
|--------|-------------|
| `addNode(node)` | Add a node (no-op if exists) |
| `addNode(node, properties)` | Add or merge node metadata |
| `addEdge(from, to, weight, properties)` | Add/update weighted directed edge; implicitly adds nodes; throws `Error` on self-loop |
| `removeNode(node)` | Remove node and all edges; throws `NodeNotFoundError` |
| `removeEdge(from, to)` | Remove edge; throws `EdgeNotFoundError` |
| `hasNode(node)` | Check if node exists |
| `hasEdge(from, to)` | Check if edge exists |
| `edgeWeight(from, to)` | Return edge weight |
| `nodes()` | List all nodes |
| `edges()` | List all edges as `[from, to]` tuples |
| `edgesWeighted()` | List all edges as `[from, to, weight]` tuples |
| `predecessors(node)` | Direct parents of node |
| `successors(node)` | Direct children of node |
| `successorsWeighted(node)` | Direct child weights as `Map<successor, weight>` |
| `size` | Number of nodes (getter) |

#### Property Methods

| Method | Description |
|--------|-------------|
| `graphProperties()` | Copy of graph-level metadata |
| `setGraphProperty(key, value)` | Set graph-level metadata |
| `removeGraphProperty(key)` | Remove graph-level metadata |
| `nodeProperties(node)` | Copy of node metadata |
| `setNodeProperty(node, key, value)` | Set node metadata |
| `removeNodeProperty(node, key)` | Remove node metadata |
| `edgeProperties(from, to)` | Copy of edge metadata, always including `weight` |
| `setEdgeProperty(from, to, key, value)` | Set edge metadata; `weight` updates `edgeWeight` |
| `removeEdgeProperty(from, to, key)` | Remove edge metadata; `weight` resets to `1.0` |

#### Algorithm Methods

| Method | Description |
|--------|-------------|
| `topologicalSort()` | Kahn's algorithm; throws `CycleError` |
| `hasCycle()` | DFS three-color cycle detection |
| `transitiveClosure(node)` | All nodes reachable downstream, never `node` itself (returns `Set`) |
| `transitiveDependents(node)` | All nodes that depend on node, never `node` itself (returns `Set`) |
| `independentGroups()` | Partition into parallel execution levels |
| `stronglyConnectedComponents()` | Maximal mutually reachable node groups, sorted deterministically |
| `condensation()` | Frozen DAG quotient with stable component indices and deduplicated crossing edges |
| `affectedNodes(changed)` | Changed nodes + all transitive dependents (returns `Set`) |

### Error Classes

- `CycleError` -- includes `.cycle` property with the cycle path: each node once,
  then the first again (`["A", "B", "C", "A"]`; a self-loop is `["A", "A"]`)
- `NodeNotFoundError` -- includes `.node` property
- `EdgeNotFoundError` -- includes `.fromNode` and `.toNode` properties
- `InvalidOptionError` -- a render option outside its set
- `OutputLimitExceededError` -- a rendering larger than `maxOutputBytes`

No algorithm recurses on the graph, so depth is limited by memory, not by the
call stack.

## Rendering

`toDot`, `toMermaid` and `toAsciiTable` accept a `Graph` or a
`LabeledDirectedGraph`. Names and labels are treated as data: none of them can
add a node, an edge, a link or a table row (CWE-74).

Pass `maxOutputBytes` to bound a DOT, Mermaid or ASCII result in UTF-8 bytes.
DOT and Mermaid measure the escaped chunks before collecting the output.
ASCII tables default to 16 MiB. The hard limit on a supplied budget is 256 MiB.

```typescript
const g = new Graph();
g.addEdge('say "hi"', "B");

toDot(g);
// digraph "G" {
//     rankdir=LR;
//     "B";
//     "say \"hi\"";
//     "say \"hi\"" -> "B";
// }

toMermaid(g);
// graph LR
//     n0["B"]
//     n1["say #34;hi#34;"]
//     n1 --> n0
```

| Function | Escaping and limits |
|---|---|
| `toDot` | every identifier is a quoted string; `initial` must name a node, and is refused if a node is named `""`; `nodeAttrs` keys are limited to `shape`, `color`, `fillcolor`, `fontcolor`, `style`, `label`, `penwidth`, `peripheries` |
| `toMermaid` | ids are `n0`, `n1`, ...; names appear only as entity-coded labels; `initial` must name a node |
| `toAsciiTable` | `\`, `\|`, `,`, a lone `-` and control characters are escaped; `maxOutputBytes` defaults to 16 MiB |

Control, zero-width and bidirectional characters are shown as `\uXXXX` in DOT
and the table. A `node:coverage` comment in `src/` fails the test program.

Escaping makes text safe as DOT, Mermaid or a table only. HTML-encode it before
putting it in a page, and run Mermaid with `securityLevel: "strict"`.

## Internal Design

The graph uses two weighted adjacency maps (`Map<string, Map<string, number>>`):

- `_forward.get(u)` = map of successor node to edge weight
- `_reverse.get(v)` = map of predecessor node to edge weight

This dual-map design makes both forward and reverse traversals O(1) per edge, which is essential for algorithms like `transitiveDependents` that walk edges backwards.

Property bags use JSON-like scalar values (`string | number | boolean | null`) and are stored in Maps, so any key, `__proto__` included, is an ordinary key. Edge properties are found by the ordered pair (from, to), so `A -> B` and `B -> A` can carry different weights and metadata.

## Source files

`tsconfig.json` lists every source file by name under `"files"`. There is no
`include` glob: a new file is added to the list by hand, and a removed one is
taken out. `BUILD` runs `code/scripts/check_source_list.py`, which fails on a
file in `src/` that is not listed and on a listed file that is not there.

This hand-written list is interim. When the package joins Kiln (KILN22 slice 2
onward), its Kiln change-log declarations take the list over, as Kiln's input
record, with a tombstone for each removed file.

## Running Tests

The tests live in
[`code/programs/typescript/directed-graph-test-cli`](../../../programs/typescript/directed-graph-test-cli);
this package's `BUILD` only builds and type-checks. See that program's `README.md`.

Warrant contract: pending (`code/specs/contracts/directed-graph/`).
