# go/graph

Undirected weighted graph package with adjacency-list and adjacency-matrix
storage, plus the core DT00 algorithms.

```go
g := graph.New(graph.AdjacencyList)
g.AddNode("London", graph.PropertyBag{"kind": "city"})
g.AddEdge("London", "Paris", 300, graph.PropertyBag{"route": "train"})
g.AddEdge("London", "Amsterdam", 520)

properties, _ := g.EdgeProperties("Paris", "London")
fmt.Println(properties["weight"]) // 300

path, _ := graph.ShortestPath(g, "London", "Paris")
bridges := graph.Bridges(g)
cycle := graph.HasCycle(g)
trail, hasTrail := graph.EulerianTrail(g)
mst, _ := graph.MinimumSpanningTree(g)
forest, _ := graph.MinimumSpanningForest(g)
```

`New(repr)` selects adjacency-list storage for `""` or `AdjacencyList`.
`AdjacencyMatrix` selects matrix storage. For compatibility, an unknown
`GraphRepr` string also uses matrix storage while `Repr()` reports that
original string. `NewConcurrentGraph` inherits this same legacy behavior.
Use `NewChecked(repr)` when a caller needs to reject typos: it accepts the
empty list alias and the two constants, and otherwise returns a nil graph
and the fixed `ErrInvalidGraphRepr` error without echoing the input. This
additive constructor does not change either legacy API. See the
[representation contract](../../../specs/DS-GRAPH-GO-REPR-CONTRACT.md).

`NewConcurrentGraphChecked(repr)` applies the same accepted values and
`ErrInvalidGraphRepr` outcome to a synchronized graph. It delegates to
`NewChecked` before wrapping the graph, so invalid input creates no usable
handle. The legacy concurrent constructor still has its documented fallback.

`Edges` returns canonical `(min endpoint, max endpoint)` pairs for finite
weights in both representations, even if matrix nodes were inserted in reverse
lexical order. Its output sorts by weight and then endpoint labels. A
self-loop appears once. `AddEdge` still treats zero as a request for default
weight one. The non-finite weight order is specified below.
The parity tests compare 768 bounded four-node cases with an independent
edge-slice model and run a replayable native fuzz campaign.

`Edges` now orders stored binary64 weights by exact IEEE-754 bits:
negative NaN patterns (reverse raw-bit order), negative infinity, negative
finite numbers, negative zero, positive zero, positive finite numbers,
positive infinity, then positive NaN patterns (raw-bit order). Canonical
endpoints break equal-bit ties. This is a comparator contract; public
`AddEdge` and `SetEdgeProperty` normalize either signed zero to weight one,
so callers cannot currently observe a stored zero through those mutations.
NaN payload bits are preserved in returned edges. See
[nonfinite ordering](../../../specs/DS-GRAPH-GO-EDGES-NONFINITE-ORDER.md).

Graph, node, and edge property bags are copied on read. The canonical edge
property `weight` is kept in sync with `EdgeWeight` and weighted algorithms.
Edge identity uses the exact unordered pair of endpoint strings, including
labels with embedded NUL bytes.

`ShortestPath` validates every stored edge before searching, including for a
same-node query. It returns an error if any weight is negative, NaN, or infinite.
`AddEdge` retains its existing zero-means-default behavior and permits finite
negative weights for algorithms such as `MinimumSpanningTree`.

`MinimumSpanningTree` validates every stored edge weight before its
empty/singleton shortcut or connectivity check. NaN and either infinity
return an error even on a self-loop, an unselected edge, or a disconnected
graph. Finite negative weights remain valid. This matches the forest's
finite-weight precondition while retaining the tree's connected-only API.
The finite-weight tests enumerate every one of the 4,096 loop-inclusive
three-node assignments from `{absent, -2, 1, 4}` under both representations
and insertion orders against an independent spanning-tree subset oracle.

`MinimumSpanningForest` returns deterministic selected edges, sorted connected
components, and their total weight. It includes isolated nodes, accepts empty
and disconnected graphs, skips self-loops, and supports finite negative edge
weights. It rejects non-finite stored edge weights and returns
`ErrForestWeightOverflow` if adding selected finite weights in deterministic
selected-edge order produces a non-finite intermediate total, even if later
cancellation could bring the mathematical sum back into range.

Call `AddEdgeChecked` and `SetEdgePropertyChecked` when an application wants
mutation-time validation of the effective edge weight. They reject negative,
NaN, or infinite canonical weights with `ErrInvalidEdgeWeight` and leave graph
state unchanged. Zero retains its existing default-to-one behavior. A
`weight` value inside `AddEdgeChecked`'s property bag does not override its
positional weight; legacy `AddEdge` and `SetEdgeProperty` retain their existing
storage semantics.

If a target is topologically reachable but every computed path distance
overflows `float64`, `ShortestPath` returns `graph.ErrPathDistanceOverflow`.
Disconnected targets keep the existing empty-path result; a finite alternative
is returned even when another route overflows. Distance calculations follow
IEEE-754 `float64` addition semantics.

`EulerianTrail` returns a node walk that uses every undirected edge exactly
once, with a separate success boolean so an edge-free successful graph has an
empty walk. It counts a self-loop as degree two and one traversal, ignores
isolated vertices when edges exist, and rejects disconnected edge-bearing
components or more than two odd-degree vertices. The lexical start and next
unused neighbor make results independent of insertion order in either
representation. Weights do not affect the route. Exhaustive five-node
loop-inclusive topologies, seeded histories, and native fuzzing check its
bounded contract; they are not a proof for unbounded graphs. Building the walk
uses O(V log V + E log E) time for adjacency lists and O(V² + E log E)
for adjacency matrices because `Edges` and incidence lists are sorted;
auxiliary storage is O(V + E).

`HasCycle` treats every self-loop as a cycle, including a self-loop at the
empty-string node label. DFS tracks parent presence separately from the
parent label, so an empty-string parent remains a real parent. Both
representations have the same result. Its raw-edge DSU model exhausts all
32,768 loop-inclusive five-node topologies for each representation and both
insertion orders, with seeded histories and bounded native fuzz; this is
finite evidence, not an unbounded proof. The DFS uses explicit frames rather
than recursive calls. A 100,000-node adjacency-list path is checked with and
without a closing cycle edge; this bounds the demonstrated depth but is not a
claim about every graph size or available memory.

`Bridges` returns the undirected edges whose removal increases the number of
connected components. Endpoints are canonicalized and results are ordered by
left endpoint, then right endpoint; each result retains the edge's weight.
The graph stores one edge per endpoint pair, so parallel edges are not
representable. Self-loops are supported and are never bridges.

The package tests also exhaust all 729 four-node graphs whose edges are absent,
weight 1, or weight 2 against an independent simple-path oracle for both
representations and every endpoint pair. The native Go fuzz target bounds input
graphs to four nodes and runs for five seconds in `BUILD` and `BUILD_windows`.
These are bounded tests, not a proof for arbitrary graph sizes or float64
distance overflow. A second bounded model property and native fuzz target cover
overflow versus reachability using both graph representations.
The bridge tests exhaust all 1,024 simple graphs on five labeled vertices in
both representations against a component-count oracle that removes each edge;
the replayable bridge fuzz encoding is limited to five vertices.

From this module directory, run the fuzz target manually with:

```sh
go test -run=^$ -fuzz=FuzzShortestPathWeightPreconditions -fuzztime=5s -parallel=1 .
go test -run=^$ -fuzz=FuzzConcurrentGraphModelHistories -fuzztime=5s -parallel=1 .
go test -run=^$ -fuzz=FuzzEdgeIdentityModel -fuzztime=5s -parallel=1 .
go test -run=^$ -fuzz=FuzzShortestPathDistanceOverflow -fuzztime=5s -parallel=1 .
go test -run=^$ -fuzz=FuzzCheckedEdgeMutationClasses -fuzztime=5s -parallel=1 .
go test -run=^$ -fuzz=FuzzMinimumSpanningForest -fuzztime=300x -parallel=1 .
go test -run=^$ -fuzz=FuzzBridgesDeletionOracle -fuzztime=30000x -parallel=1 .
go test -run=^$ -fuzz=FuzzEdgesCanonicalParity -fuzztime=30000x -parallel=1 .
go test -run=^$ -fuzz=FuzzEdgesNonfiniteParity -fuzztime=30000x -parallel=1 .
go test -run=^$ -fuzz=FuzzHasCycleRawDSU -fuzztime=3000x -parallel=1 .
go test -run=^$ -fuzz=FuzzEulerianTrailRawEdgeModel -fuzztime=3000x -parallel=1 .
go test -run=^$ -fuzz=FuzzMinimumSpanningTreeFiniteSubsetOracle -fuzztime=3000x -parallel=1 .
```

## Concurrent use

`Graph` is a single-owner type and is not safe for concurrent access. For
shared use, `ConcurrentGraph` owns the graph behind one mutex. Each operation
is atomic on its own, and `Snapshot` makes a detached read-only view for
multi-step queries and iteration:

```go
shared := graph.NewConcurrentGraph(graph.AdjacencyList)
if err := shared.AddEdge("London", "Paris", 300); err != nil {
    panic(err)
}

snapshot := shared.Snapshot()
path, err := snapshot.ShortestPath("London", "Paris")
if err != nil {
    panic(err)
}
fmt.Println(path) // [London Paris]
```

Concurrent property values must be immutable scalars (`string`, `bool`, numeric
scalars, or `nil`). Property maps are copied on input and output. A snapshot
does not change after the shared graph is modified; each edge iterator has its
own cursor.

Create concurrent graphs with `NewConcurrentGraph`; its zero value is not
usable. Copying an initialized `ConcurrentGraph` shares the same graph and
mutex. Copying an `EdgeIterator` forks its cursor at the current position;
concurrent advancement of one iterator handle is not safe.
