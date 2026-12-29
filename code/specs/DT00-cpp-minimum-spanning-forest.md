# C++ graph minimum spanning forest profile

The C++ `ca::graph` package adds `minimum_spanning_forest(const Graph&)` as a
separate operation. It does not change the existing `minimum_spanning_tree`
contract: that operation still returns the connected graph's Kruskal tree and
throws `ErrorKind::NotConnected` for a disconnected graph with more than one
node.

The forest result contains selected `WeightedEdge` values, the connected
components as sorted node-name vectors, and the sum of selected edge weights.
The edge list is deterministic: finite weights sort by their numeric total
order, with canonical endpoint names (`left`, then `right`) breaking equal
weight ties. The component list is sorted by its first (smallest) node name.
Loops are never selected. Every isolated node is a singleton component; an
empty graph has no components and an empty edge list with total `0.0`.

This API accepts negative finite edge weights. It rejects any non-finite stored
weight with `ErrorKind::InvalidWeight`, including weights on edges which the
forest would otherwise not select. It sums selected weights in deterministic
edge order using `double`; if an intermediate sum is non-finite, it throws
`ErrorKind::WeightOverflow` rather than returning an infinite total. These
errors are query-time checks: the graph's existing mutation behavior is
unchanged. The check is read-only.

The implementation is Kruskal's algorithm over `Graph::edges()` and the
existing union-find. Tests cover both graph representations, an exhaustive
four-node discrete-weight oracle, seeded graph properties, invalid weights,
overflow, deterministic ties, loops, isolates, empty input, and preservation
of the connected-only tree behavior. This is finite executable evidence, not a
formal proof for arbitrary graph sizes or floating-point inputs.
