# @coding-adventures/directed-graph

A directed graph library with weighted directed edges, graph/node/edge metadata, topological sort, cycle detection, transitive closure, and parallel execution level computation. Built for use in build systems, dependency resolution, task scheduling, and graph-defined neural-network runtimes.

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

// A topological order lists every node before the nodes it points at. Here
// an edge points at a dependency, so a build runs the order back to front.
// When several nodes are ready, the smallest name comes first.
console.log(g.topologicalSort());
// ['package', 'link', 'compile', 'parse', 'typecheck']

// The same order cut into levels; each level's nodes are independent
console.log(g.independentGroups());
// [['package'], ['link'], ['compile'], ['parse', 'typecheck']]

// What's affected if we change 'parse'? (sorted by code point)
console.log(g.affectedNodes(["parse"]));
// Set { 'compile', 'link', 'package', 'parse' }
```

## The contract

The package implements the Warrant contract in
[`code/specs/contracts/directed-graph/`](../../../specs/contracts/directed-graph/).
Its 98 examples and 20 claims all pass. In short:

- **Names and labels** are 1 to `maxNameBytes` (or `maxLabelBytes`) bytes of
  UTF-8 with no control character (U+0000-001F, U+007F-009F), no U+2028 or
  U+2029, and no lone surrogate. Anything else is `InvalidNameError` or
  `InvalidLabelError`. Property values may hold any text.
- **Limits** bound every graph; pass `limits` to change them:

  | limit | default | hard maximum |
  |---|---:|---:|
  | `maxNodes` | 65,536 | 1,048,576 |
  | `maxEdges` | 262,144 | 4,194,304 |
  | `maxNameBytes` | 1,024 | 4,096 |
  | `maxLabelBytes` | 256 | 4,096 |
  | `maxProperties` (per list) | 64 | 1,024 |
  | `maxValueBytes` | 4,096 | 65,536 |
  | `maxPropertyBytes` (whole graph) | 16 MiB | 64 MiB |

  A render's `maxOutputBytes` defaults to 16 MiB, at most 256 MiB.
- **Every refused call changes nothing**, and every refusal is a
  `DirectedGraphError` with one of fourteen codes, `DG-001` to `DG-014`. An
  error carries its code and a fixed message, never a name you passed in
  (CWE-209); ask `findCycle()` for a cycle.
- **Every list is in canonical order**: by Unicode code point, whatever order
  things were added in. A topological sort takes the smallest ready node first.

```typescript
const big = new Graph({ limits: { maxNodes: 200_000 } });
try {
  new Graph().addEdge("a", "a");
} catch (error) {
  // error instanceof SelfLoopError; error.code === "DG-007"
}
```

### Hostile input

Types vanish at run time, so every input is handled as if it might be
hostile (`src/input.ts`):

- **Read once.** Options, limits, property bags and pairs, and DOT attributes
  are copied once into the package's own objects; checks run on the copy and
  the copy is what is stored or written. A getter that answers differently the
  second time cannot slip a value past a check (CWE-367).
- **Bounded first.** A property list longer than `maxProperties` is refused on
  its length before any entry is read; `affectedNodes` reads one name at a time
  and stops one past `maxNodes`, so an endless iterable is refused (CWE-400,
  CWE-835).
- **Closed errors.** A getter, Proxy trap or iterator that throws becomes the
  contract error for that input (`InvalidPropertyError`, `InvalidLimitError`,
  `InvalidOptionError`, `InvalidNameError`). Whatever caller code throws is
  never passed on -- not even an object that claims to be a
  `DirectedGraphError`, which `instanceof` alone cannot tell from a real one.
- **Own, plain input.** Options are read from the caller's own properties
  only (a polluted `Object.prototype` configures nothing), and a property bag
  must be an array of pairs or a plain object: a `Map`, a `String` object or
  a class instance is refused rather than misread.
- **A meter only counts.** The step `meter` is called once per algorithm,
  with the total, after the algorithm has finished; one that throws is
  ignored, and one that changes the graph can no longer disturb the run.
- **Renderers draw the graph, not what it claims.** They read the graph once
  through the frozen prototype methods, so an override on an instance or a
  subclass is never called, and check every name, label and edge end; a
  graph that fails is refused with `InvalidOptionError`.
- **Private state.** Internal maps are `#private` fields and internal calls
  never go through overridable methods, so neither an outside write nor a
  subclass can change what the package stores, checks or draws.
- **Changes are all-or-nothing even when the stack runs out.** A `RangeError`
  from a nearly full call stack leaves the graph as it was, hidden counters
  included, or finished. This holds by construction -- every mutation does
  its first change with the call that can throw, then only no-heavier
  built-in calls, then updates counters -- and by a test that runs every
  mutator, warmed up, at every stack depth across the edge under 16 stack
  alignments. It is evidence, not a proof: an engine could still deoptimize
  between two built-in calls.
- **Out of scope:** calling a method with a `this` that is not a graph
  (`Graph.prototype.nodes.call({})`) throws `TypeError`, as built-in methods
  such as `Map.prototype.get.call({})` do.

`tests/fault-injection.test.ts` in the test program plants each of these
faults at every entry point, and `tests/red-team.test.ts` keeps every break
an independent red team and a security review demonstrated.

## API Reference

### Graph

`new Graph({ allowSelfLoops?, limits?, meter? })`. `meter` is a function
called with units of algorithm work; tests inject a counter to check that
every algorithm stays linear-ish (CWE-407). The default counts nothing.

#### Core Methods

| Method | Description |
|--------|-------------|
| `addNode(node)` | Add a node (no-op if exists) |
| `addNode(node, properties)` | Add or merge node metadata |
| `addEdge(from, to, weight, properties)` | Add/update weighted directed edge; implicitly adds nodes; a self-loop is `SelfLoopError` unless `allowSelfLoops`; a weight must be finite |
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
| `edgeCount` | Number of edges (getter) |
| `limits` | The limits in force (getter) |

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
| `graphPropertyList()`, `nodePropertyList(node)`, `edgePropertyList(from, to)` | The same, as sorted `[key, value]` pairs |

Properties may be given as an object or as `[key, value]` pairs; pairs carry a
`__proto__` key as plain data.

#### Algorithm Methods

| Method | Description |
|--------|-------------|
| `topologicalSort()` | Kahn's algorithm, smallest ready node first; throws `CycleError` |
| `hasCycle()` | DFS three-color cycle detection |
| `findCycle()` | A cycle as `[v0, ..., v0]`, depth-first from the smallest node, or `null` |
| `transitiveClosure(node)` | All nodes reachable downstream, never `node` itself (returns `Set`) |
| `transitiveDependents(node)` | All nodes that depend on node, never `node` itself (returns `Set`) |
| `independentGroups()` | Partition into parallel execution levels |
| `affectedNodes(changed)` | Changed nodes that exist + all their transitive dependents (returns `Set`); more names than `maxNodes` is `NodeLimitExceededError` |

### Error Classes

Every error is a `DirectedGraphError` with `.code` and `.codeName`:

| code | class | when |
|---|---|---|
| DG-001 | `InvalidLimitError` | a limit that is not a whole number in range |
| DG-002 | `InvalidNameError` | a node name outside the rules above |
| DG-003 | `InvalidLabelError` | an edge label outside the rules above |
| DG-004 | `InvalidWeightError` | a weight that is not a finite number |
| DG-005 | `InvalidPropertyError` | a bad key or value, a repeated key, `weight` given to `addEdge` |
| DG-006 | `InvalidOptionError` | a render option outside its set |
| DG-007 | `SelfLoopError` | an edge from a node to itself, when not allowed |
| DG-008 | `NodeNotFoundError` | the node is not in the graph |
| DG-009 | `EdgeNotFoundError` | the edge is not in the graph |
| DG-010 | `CycleError` | an order was asked of a graph with a cycle |
| DG-011 | `NodeLimitExceededError` | more nodes than `maxNodes` |
| DG-012 | `EdgeLimitExceededError` | more edges than `maxEdges` |
| DG-013 | `PropertyLimitExceededError` | more properties, or bytes, than allowed |
| DG-014 | `OutputLimitExceededError` | a rendering larger than `maxOutputBytes` |

Errors carry no names, paths or cycles: a caller's data never reaches a log
through an error message.

No algorithm recurses on the graph, so depth is limited by memory, not by the
call stack.

## Rendering

`toDot`, `toMermaid` and `toAsciiTable` accept a `Graph` or a
`LabeledDirectedGraph`. Names and labels are treated as data: none of them can
add a node, an edge, a link or a table row (CWE-74). Options are checked
first, then the nodes they name, then the output budget.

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
| `toDot` | every identifier is a quoted string; `initial` must name a node (no node can be named `""`, the start marker); `nodeAttrs` must be a `Map` whose keys are limited to `shape`, `color`, `fillcolor`, `fontcolor`, `style`, `label`, `penwidth`, `peripheries`; `maxOutputBytes` defaults to 16 MiB |
| `toMermaid` | ids are `n0`, `n1`, ...; names appear only as entity-coded labels; `initial` must name a node; `maxOutputBytes` defaults to 16 MiB |
| `toAsciiTable` | `\`, `\|`, `,`, a leading `-`, spaces at either end and invisible characters are escaped; `maxOutputBytes` defaults to 16 MiB |

Every control, format, bidirectional, blank or otherwise invisible code point
(Unicode Cc, Cf, Zl, Zp, Cs, Co, Cn, Default_Ignorable_Code_Point,
Bidi_Control, every space separator but U+0020, U+2800 and U+FFFC --
variation selectors and Hangul fillers included) is shown as `\uXXXX` or
`\u{XXXXX}` in DOT and the table, and so is a combining mark that starts a
name or follows an escape. Look-alike letters (Latin "a", Cyrillic "а") and
Unicode normalization ("é" against "e" plus U+0301) are out of scope. Inside a labeled arrow's label, `\` and `,`
are escaped so one label never reads as two. In the table, a cell starting
with `-` and spaces at either end of a name are escaped. DOT's graph `name` and attribute values must be well-formed text of at
most 4096 bytes. A pair's labels are escaped one at a time against the budget,
so refusing a huge label set is cheap. A `node:coverage` comment in `src/` fails the test program.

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

Warrant contract: [`code/specs/contracts/directed-graph/directed-graph.warrant`](../../../specs/contracts/directed-graph/directed-graph.warrant).
The test program runs every example in it and checks every claim on
generated graphs.
