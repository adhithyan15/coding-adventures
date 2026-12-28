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
  `minimum_spanning_forest` for disconnected graphs and isolated nodes, plus
  `bridges`, `articulation_points`, `is_bipartite`,
  `two_edge_connected_components`, `biconnected_components`, and
  `edge_connectivity` and `vertex_connectivity` for deterministic connectivity
  queries, plus
  `eulerian_trail` for an edge-once route.

Where the Rust crate returns `Result`, this port throws `ca::graph::Error`
(carrying an `ErrorKind`). Edge sorting uses a faithful `total_cmp` (Rust
`f64::total_cmp`) so ordering matches even across ±0.

## API

```cpp
#include "graph_iterators.hpp"
#include "bridges.hpp"
#include "articulation_points.hpp"
#include "bipartite.hpp"
#include "eulerian_trail.hpp"
#include "two_edge_connected_components.hpp"
#include "biconnected_components.hpp"
#include "edge_connectivity.hpp"
#include "vertex_connectivity.hpp"
namespace g = ca::graph;

g::Graph gr(g::Repr::AdjacencyList);
gr.add_edge("London", "Amsterdam", 520.0);
gr.add_edge("Amsterdam", "Berlin", 655.0);

auto path = g::shortest_path(gr, "London", "Berlin");   // {London, Amsterdam, Berlin}
auto mst  = g::minimum_spanning_tree(gr);
auto forest = g::minimum_spanning_forest(gr);
// forest.edges, forest.components, forest.total_weight
auto bridge_edges = g::bridges(gr); // sorted vector<pair<string, string>>
auto cut_vertices = g::articulation_points(gr); // sorted node IDs
bool bipartite = g::is_bipartite(gr);
auto edge_components = g::two_edge_connected_components(gr);
auto blocks = g::biconnected_components(gr);
std::size_t min_cut = g::edge_connectivity(gr);
std::size_t vertex_cut = g::vertex_connectivity(gr);
auto trail = g::eulerian_trail(gr); // optional<vector<string>>

for (const std::string& node : g::bfs_range(gr, "London")) {
    // Nodes arrive in the same deterministic order as g::bfs.
}
auto depth_first = g::dfs_range(gr, "London");
```

`minimum_spanning_tree` keeps its connected-only behavior and throws
`ErrorKind::NotConnected` when the graph is disconnected. The additive forest
API returns sorted selected edges and sorted connected components (including
singletons); it ignores loops, accepts finite negative weights, rejects any
non-finite stored weight, and throws `ErrorKind::WeightOverflow` if its
deterministic `double` total becomes non-finite. See
[`DT00-cpp-minimum-spanning-forest`](../../specs/DT00-cpp-minimum-spanning-forest.md)
for the profile contract.

`bfs_range` and `dfs_range` are additive C++17 range APIs; eager `bfs` and
`dfs` remain available. Creating a range validates the start and copies the
complete `Graph` value, including its property maps. This factory work and
storage are proportional to the copied graph value; the adjacency matrix
itself contributes O(V²) copy work and storage. Property payloads contribute to
the copy cost, so no separate exact list-copy bound is promised. Traversal
output is lazy: each `begin()` starts an independent traversal over the
captured copy, and consumers can stop before exhausting it. Later source-graph
edits do not affect the range, and the source graph need not outlive it.
Concurrent mutation during the factory's copy is unsupported.

`bridges(gr)` returns sorted canonical endpoint pairs for edges whose removal
increases the number of connected components. It handles disconnected graphs;
self-loops are never bridges. The graph representation stores at most one edge
per endpoint pair, so parallel edges are outside the API. The iterative
low-link walk uses map-based discovery/low lookups: adjacency-list time is
O((V+E) log V), while the adjacency matrix's row scans make worst-case time
O(V² log V); auxiliary traversal state is O(V+E).

`articulation_points(gr)` returns sorted node IDs whose removal increases the
original component count. It applies the root child-count and non-root low-link
rules across every connected component; isolated vertices and self-loops do
not create cut vertices. The walk is iterative. Map lookups cost O(log V):
adjacency-list time is O((V+E) log V), while matrix row scans give O(V² log V)
worst-case time and O(V+E) auxiliary traversal storage.

`is_bipartite(gr)` checks every connected component with an iterative
two-coloring traversal. Empty graphs and isolated vertices return `true`; any
self-loop returns `false`. Weights are ignored. Map lookups cost O(log V):
adjacency-list time is O((V+E) log V), while matrix row scans give O(V² log V)
worst-case time; the color map and traversal queue use O(V) auxiliary storage.

`two_edge_connected_components(gr)` returns a sorted partition of all node IDs
into maximal sets that remain connected after any single edge is removed. It
finds bridges and traverses the graph while skipping those edges; isolates are
singletons, loops do not connect distinct nodes, and edge weights are ignored.
The graph stores no parallel edges. With `std::map`/`std::set` lookups,
adjacency-list time is O((V+E) log V), while matrix row scans yield O(V² log V)
worst-case time. Auxiliary storage is O(V+E).

`biconnected_components(gr)` returns sorted vertex sets for the vertex-biconnected
edge blocks. Articulation vertices can appear in more than one block, each
bridge is a two-vertex block, and nodes without non-loop edges are singleton
blocks. Self-loops are ignored for block formation and parallel edges are not
representable. The implementation uses iterative Tarjan low-link frames and an
edge stack; endpoint indexing, adjacency/output sorting, and auxiliary storage
are accounted for in the local complexity rather than presenting a tight
closed-form bound.

`edge_connectivity(gr)` returns the global minimum number of unit edges crossing
a nontrivial vertex cut. It uses deterministic Stoer–Wagner phases with ties
resolved by sorted node IDs. Empty/singleton and disconnected graphs return
zero; loops and weights are ignored, and parallel edges are not representable.
The capacity matrix takes O(V²) storage and the algorithm takes O(V³) time.

`vertex_connectivity(gr)` returns the global minimum number of vertices whose
removal separates a pair of surviving vertices. It returns zero for graphs with
at most one node or for disconnected graphs; a complete graph returns `V-1`, so
K2 has connectivity one. Loops and weights are ignored, and parallel edges are
not representable. For each nonadjacent endpoint pair it builds a vertex-split
network and runs deterministic Edmonds–Karp max-flow with unit capacities on
internal vertex arcs. The worst-case time is O(V³(V+E)²) across endpoint pairs;
network and adjacency storage is O(V²+E).

`shortest_path(gr, start, end)` validates every stored edge before checking
whether either endpoint is missing or both endpoints are equal. Any negative or
non-finite edge anywhere in the graph throws `ErrorKind::InvalidWeight`; valid
graphs retain the vector result, including an empty vector for no route. This
precondition does not treat finite path-sum overflow as an invalid edge.

`shortest_path_with_overflow(gr, start, end)` preserves the same finite route
selection and missing/disconnected empty-vector result, but throws
`ErrorKind::WeightOverflow` when endpoints exist, a topological route exists,
and every accumulated route sum overflows. A finite alternate route wins.

`eulerian_trail(gr)` returns a deterministic node sequence that consumes every
undirected edge exactly once, or `std::nullopt` if no trail exists. An edge-free
graph returns an engaged empty sequence, including when it has isolated nodes.
For graphs with edges, isolated nodes do not affect connectivity; all edge-bearing
nodes must lie in one component and there must be zero or two odd-degree nodes.
Loops have degree two but are traversed once. Edge weights are ignored, and the
`Graph` representation does not support parallel edges. Canonically sorted edge
IDs and neighbor incidences determine the output. The iterative Hierholzer walk
uses O(V+E) auxiliary state after `Graph::edges()`; endpoint indexing uses
`std::map` and incidence sorting adds O(E log E) worst-case work. Matrix edge
enumeration itself scans O(V²) cells.

## Building

Builds through the shared [`iso-harness`](../../c/iso-harness) engine under every
ISO C++ compiler on `PATH` with `-std=c++17 -pedantic-errors -Wall -Wextra
-Werror`:

```sh
sh BUILD          # POSIX: g++ and/or clang++
```

Each compiler prints `N checks, 0 failed`.
