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
mst, _ := graph.MinimumSpanningTree(g)
forest, _ := graph.MinimumSpanningForest(g)
```

Graph, node, and edge property bags are copied on read. The canonical edge
property `weight` is kept in sync with `EdgeWeight` and weighted algorithms.
Edge identity uses the exact unordered pair of endpoint strings, including
labels with embedded NUL bytes.

`ShortestPath` validates every stored edge before searching, including for a
same-node query. It returns an error if any weight is negative, NaN, or infinite.
`AddEdge` retains its existing zero-means-default behavior and permits finite
negative weights for algorithms such as `MinimumSpanningTree`.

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

`Bridges` returns the undirected edges whose removal increases the number of
connected components. Endpoints are canonicalized and results are ordered by
left endpoint, then right endpoint; each result retains the edge's weight.
The graph stores one edge per endpoint pair, so parallel edges are not
representable. Self-loops are supported and are never bridges.

`Edges()` returns canonical endpoint labels for finite undirected edges in
both representations, including when matrix nodes were registered in
reverse lexical order. This preserves snapshot edge and iterator reads.
Non-finite weight ordering is outside this bounded parity check.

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
own cursor. `snapshot.NodesIterator()` likewise owns the snapshot's node order:
list labels are sorted, while matrix labels follow surviving registration order.
Its `Next()` result distinguishes a valid empty label (`"", true`) from
exhaustion (`"", false`).

`snapshot.NeighborsIterator(node)` returns the same copyable iterator over a
detached, lexically sorted neighbor sequence in both representations. A missing
node returns `NodeNotFoundError` and no iterator. A new call creates an
independent cursor, and a copied iterator value forks its cursor position;
advancing the same handle from two
goroutines is unsupported.

`snapshot.NeighborsWeightedIterator(node)` returns a detached, lexically sorted
sequence of `WeightedNeighbor{Node, Weight}` values in both representations.
A missing node returns `NodeNotFoundError` and no iterator; an isolated node
returns an empty iterator. Each call owns a fresh cursor, and copying its value
forks the current cursor position. An edge added with weight zero has the
graph's normalized weight one in this read. Advancing one handle concurrently
is unsupported.

Create concurrent graphs with `NewConcurrentGraph`; its zero value is not
usable. Copying an initialized `ConcurrentGraph` shares the same graph and
mutex. Copying an `EdgeIterator` forks its cursor at the current position;
concurrent advancement of one iterator handle is not safe.
