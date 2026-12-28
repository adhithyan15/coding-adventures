# Java graph minimum spanning forest specification

`UndirectedWeightedGraph` is the narrow edge-source contract for algorithms that
need the finite weighted edges of a simple undirected graph. It provides node
and edge snapshots; `WeightedGraph` alone does not promise either undirected
semantics or edge enumeration. `Graph` implements this contract.

`MinimumSpanningForest.compute` applies deterministic Kruskal ordering: ascending
weight, then the first and second canonical endpoint names in Java string order.
Canonical endpoints are ordered by `String.compareTo`. Self-loops are ignored.
The result spans every connected component, including isolated nodes; the empty
graph has zero components. For `V` vertices and `C` components, the selected
edge count is `V-C`.

The result owns an immutable selected-edge snapshot. It reports the component
count and a sum status separately: a finite representable sum is available as
`OptionalDouble`; otherwise the status is `OVERFLOW` and that optional is empty.
No infinity value represents a missing sum. A single `Double.MAX_VALUE` edge
has a finite sum; a sum exceeding finite `double` range overflows while all
selected edges remain present.
