# CodingAdventures::Graph

DT00 undirected weighted graph for Perl.

Features:

- adjacency-list and adjacency-matrix representations
- weighted undirected edges
- graph, node, and edge property bags
- BFS, DFS, connectivity, connected components, cycle detection, bipartite query
- shortest path and minimum spanning tree

`is_bipartite` checks every component with an iterative two-color traversal.
It counts zero-weight edges and rejects self-loops or odd cycles; an empty
graph is bipartite. The query supports both graph representations and leaves
nodes, edges, and property bags unchanged.

```perl
use CodingAdventures::Graph;

my $graph = CodingAdventures::Graph->new(repr => 'adjacency_list');
$graph->add_edge('A', 'B', 0);
$graph->add_edge('B', 'C');
my $two_colorable = $graph->is_bipartite;  # true for this path
```

`has_cycle` uses an iterative depth-first traversal, so it does not recurse
through a deep path. It reports self-loops and cycles in any component in
either representation, including edges with zero weight, without changing the
graph.
