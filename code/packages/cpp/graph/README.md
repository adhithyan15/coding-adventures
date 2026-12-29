# graph (C++)

An **undirected weighted graph**, header-only, ISO C++17. A faithful port of the
Rust [`graph`](../../rust/graph) crate, in namespace `ca::graph`: string-named
nodes, weighted undirected edges, heterogeneous property bags, and the standard
graph algorithms.

## What it does

- **Two representations** — `Repr::AdjacencyList` and `Repr::AdjacencyMatrix`,
  both faithfully implemented, producing identical observable output.
- **Ordered semantics** — backed by `std::map` / `std::set` (a direct analogue
  of Rust's `BTreeMap` / `BTreeSet`), so `nodes()`, `neighbors()`, `edges()`,
  and every traversal come out sorted and deterministic.
- **Property bags** — `PropertyValue` (string / number / bool / null) in ordered
  `PropertyBag` maps on the graph, its nodes, and its edges; every edge always
  exposes a `"weight"` property mirroring its numeric weight.
- **Algorithms** — free functions `bfs`, `dfs`, `is_connected`,
  `connected_components`, `has_cycle`, `shortest_path` (BFS for unit weights,
  else Dijkstra), `minimum_spanning_tree` (Kruskal + union-find), and
  `minimum_spanning_forest` for disconnected graphs and isolated nodes. The
  separate `vertex_connectivity.hpp` and `edge_connectivity.hpp` headers add
  global unit-vertex and unit-edge cut queries. The standalone
  `biconnected_components.hpp` header adds vertex-biconnected edge blocks.
  The standalone `bridges.hpp` header adds an iterative bridge query.
  The standalone `two_edge_connected_components.hpp` header adds the sorted
  partition that survives every individual edge deletion. The standalone
  `eulerian_trail.hpp` header adds a deterministic edge-once walk. The
  standalone `bipartite.hpp` header adds a whole-graph two-color query. The
  standalone `articulation_points.hpp` header adds sorted cut vertices.
  `graph_iterators.hpp` adds lazy-output BFS and DFS traversal ranges.
- **Opt-in synchronized owner** — `concurrent_graph.hpp` adds copied handles
  that share one graph behind a reader/writer lock. Each method is one atomic
  owner operation; `snapshot()` returns an independent `Graph` for algorithms.

Where the Rust crate returns `Result`, this port throws `ca::graph::Error`
(carrying an `ErrorKind`). Edge sorting uses a faithful `total_cmp` (Rust
`f64::total_cmp`) so ordering matches even across ±0.

## API

```cpp
#include "graph.hpp"
#include "vertex_connectivity.hpp"
#include "edge_connectivity.hpp"
#include "biconnected_components.hpp"
#include "bridges.hpp"
#include "two_edge_connected_components.hpp"
#include "eulerian_trail.hpp"
#include "bipartite.hpp"
#include "articulation_points.hpp"
#include "graph_iterators.hpp"
namespace g = ca::graph;

g::Graph gr(g::Repr::AdjacencyList);
gr.add_edge("London", "Amsterdam", 520.0);
gr.add_edge("Amsterdam", "Berlin", 655.0);

auto path = g::shortest_path(gr, "London", "Berlin");   // {London, Amsterdam, Berlin}
auto mst  = g::minimum_spanning_tree(gr);
auto forest = g::minimum_spanning_forest(gr);
auto vertex_cut = g::vertex_connectivity(gr);
auto edge_cut = g::edge_connectivity(gr);
auto blocks = g::biconnected_components(gr);
auto cut_edges = g::bridges(gr);
auto durable_edge_components = g::two_edge_connected_components(gr);
auto trail = g::eulerian_trail(gr); // optional<vector<string>>
bool bipartite = g::is_bipartite(gr);
auto cut_vertices = g::articulation_points(gr);
for (const std::string& node : g::bfs_range(gr, "London")) {
    // Stop early or consume the same order as eager g::bfs(gr, "London").
    (void)node;
}
// forest.edges, forest.components, forest.total_weight
```

For shared ownership across threads, include `concurrent_graph.hpp` and link
the consumer with `-pthread` on platforms that require it:

```cpp
#include "concurrent_graph.hpp"
namespace g = ca::graph;

g::ConcurrentGraph shared(g::Repr::AdjacencyList);
auto another_handle = shared;  // Both handles share one lock and graph.
shared.add_edge("London", "Berlin", 980.0);
auto frozen = another_handle.snapshot();
for (const auto& node : shared.bfs_range("London")) {
    (void)node;  // The range owns a detached graph snapshot.
}
```

`ConcurrentGraph` is opt-in; existing `Graph` and free algorithms keep their
sequential API. Public inputs are copied before locking. Reads return owned
values, and no live reference or iterator escapes. A write copies the graph,
applies one operation to the copy, then swaps it into the shared owner. Thus
an exception during copy or mutation leaves the previous owner state intact,
but each write pays an extra O(V+E) copy for the list representation or O(V²)
for the matrix representation, plus property data. Separate method calls do
not form a transaction. Snapshot algorithms and lazy traversal ranges run
without holding the owner lock. The C++ standard does not promise fairness
between readers and writers for `std::shared_mutex`. As with other C++ handles,
the caller must not destroy or reassign the *same handle object* while a thread
uses it; separate copied handles may be used concurrently.

`shortest_path(gr, start, end)` validates every stored edge before checking
whether an endpoint is missing or both endpoints are equal. A negative or
non-finite weight anywhere in the graph throws `ErrorKind::InvalidWeight`;
valid disconnected queries keep the empty-vector result. This precondition
does not treat finite path-sum overflow as an invalid edge.

`shortest_path_with_overflow(gr, start, end)` preserves the finite route
selection and missing/disconnected empty-vector result, but throws
`ErrorKind::WeightOverflow` when endpoints exist, the topology connects them,
and every accumulated route sum overflows. A finite alternate route wins.

`vertex_connectivity(gr)` returns the minimum number of vertices whose
removal separates a pair of surviving vertices. It returns zero for empty,
singleton, or disconnected graphs; a complete graph returns `V-1` (including
K2=1). Loops and weights are ignored; this simple Graph has no parallel edges.
The query uses a node-split unit-capacity flow network for each nonadjacent
endpoint pair. Worst-case time is O(V³(V+E)²) and network storage O(V²+E).

`edge_connectivity(gr)` returns the smallest number of unit edges crossing a
nontrivial vertex cut. Deterministic Stoer–Wagner phases break ties by sorted
node IDs. Empty, singleton, and disconnected graphs return zero; loops and
weights are ignored, and this Graph has no parallel edges. The capacity matrix
uses O(V²) storage, and the algorithm runs in O(V³) time.

`biconnected_components(gr)` returns sorted vertex sets for each
vertex-biconnected edge block. An articulation vertex may occur in multiple
blocks; a bridge gives a two-vertex block, and vertices with no non-loop edges
give singleton blocks. Loops and weights are ignored; parallel edges are not
representable. The iterative low-link traversal avoids recursion depth limits.
Its frame and edge-stack traversal uses O(V+E) time and auxiliary storage
after edge indexing; sorting edges, adjacency rows, and returned blocks adds
ordering costs.

`bridges(gr)` returns sorted canonical endpoint pairs for edges whose removal
increases the connected-component count. It visits disconnected components,
ignores loops and weights, and has no parallel-edge case in this Graph API.
Its explicit low-link frames avoid recursive stack depth on long paths.
Ordered discovery/low-link maps give an adjacency-list bound of
O((V+E) log V); matrix neighbor scans give O(V² log V) worst-case time.
Auxiliary traversal storage is O(V+E).

`two_edge_connected_components(gr)` returns a sorted partition: two nodes
share a component exactly when they are connected originally and remain
connected after every individual edge deletion. It removes the bridge edges
and traverses the remaining graph. Isolates, including loop-only nodes, are
singletons; loops and weights do not join nodes, and this Graph has no
parallel-edge representation.

`eulerian_trail(gr)` returns a deterministic node sequence consuming every
undirected edge exactly once, or `std::nullopt` when no trail exists. An
edge-free graph returns an engaged empty sequence, including with isolates.
Otherwise it ignores isolates, requires connected edge-bearing support and
zero or two odd-degree nodes, counts loops twice in degree and once in the
route, and ignores weights. This Graph does not represent parallel edges.
Sorted edge IDs and incidences determine the route. The iterative walk uses
O(V+E) auxiliary state after `Graph::edges()`; endpoint indexing and sorting
add logarithmic costs, and matrix edge enumeration scans O(V²) cells.

`is_bipartite(gr)` checks every connected component with an iterative
two-color queue. Empty graphs and isolates return true; a self-loop or an
edge between equally colored vertices returns false. Edge weights do not
affect the result. Ordered map lookups cost O(log V): adjacency-list time is
O((V+E) log V), matrix row scans give O(V² log V) worst-case time, and the
color map and queue use O(V) auxiliary storage.

`articulation_points(gr)` returns sorted node IDs whose removal increases
the original number of connected components. Isolates and loops do not
create cut vertices; weights and properties do not affect the result. The
iterative low-link traversal applies the root child-count and non-root low
threshold rules without recursion proportional to path depth. Ordered maps
give O((V+E) log V) adjacency-list time, matrix row scans give O(V² log V)
worst-case time. Retained per-frame neighbor copies use O(V+E) auxiliary
storage for adjacency lists and O(V²) worst-case for matrices.

`bfs_range(gr, start)` and `dfs_range(gr, start)` retain eager traversal
order while yielding nodes as consumers advance. The factory validates the
start and copies the complete Graph, including properties; later edits and
source destruction do not alter the range. Every `begin()` starts independent
state, and copied cursors retain their prior positions. A missing start
throws the eager API's `NodeNotFound` error at factory call. Construction
copies the Graph value, so its work/storage scale with that value (the matrix
alone costs O(V²)); output traversal is lazy, and concurrent mutation during
capture is unsupported.

`minimum_spanning_tree` keeps its connected-only behavior and throws
`ErrorKind::NotConnected` when the graph is disconnected. The additive forest
API returns sorted selected edges and sorted connected components (including
singletons); it ignores loops, accepts finite negative weights, rejects any
non-finite stored weight, and throws `ErrorKind::WeightOverflow` if its
deterministic `double` total becomes non-finite. See
[`DT00-cpp-minimum-spanning-forest`](../../specs/DT00-cpp-minimum-spanning-forest.md)
for the profile contract.

## Building

Builds through the shared [`iso-harness`](../../c/iso-harness) engine under every
ISO C++ compiler on `PATH` with `-std=c++17 -pedantic-errors -Wall -Wextra
-Werror`:

```sh
sh BUILD          # POSIX: g++ and/or clang++
```

Each compiler prints `N checks, 0 failed`.

## Measuring the synchronized owner

The opt-in `tools/bench_concurrent.sh` driver compares list and matrix
representations with the same prebuilt node and edge fixtures. It validates
fixture digests against an independent local model and runs a deliberately
wrong checksum control before timing. The default command emits CSV with raw
nanoseconds-per-operation samples and summary statistics; a case selector
replays one row:

```sh
sh tools/bench_concurrent.sh > concurrent-measure.csv
sh tools/bench_concurrent.sh --case 64:sparse:write:list
```

Cases use 64 and 192 nodes, sparse/medium/dense edge sets, clone-and-swap
edge writes, detached snapshots, and single-thread 90/10 and 50/50 read/write
sequences. The runner uses three warmup batches and eleven measured batches
of 100 operations per case. Timing is deliberately separate from `BUILD`:
its numbers depend on the host, compiler, scheduler and fixture shape. The
driver reports no fairness or CPU-cache-miss conclusion without corresponding
measurements. See `DT00D-cpp-concurrent-measurement.md` and the scoped
verification receipt for the exact method and a recorded run.
