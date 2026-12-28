# graph

Weighted undirected graph for Rust with both adjacency-list and adjacency-matrix storage.

## What It Provides

- `Graph` with `GraphRepr::AdjacencyList` and `GraphRepr::AdjacencyMatrix`
- Weighted undirected edges, including self-loops
- `bfs`, `dfs`, `is_connected`, `connected_components`, `has_cycle`
- `shortest_path` and `minimum_spanning_tree`
- `TraversalGraph` for reusing BFS/DFS helpers from other graph-shaped crates

## Usage

```rust
use graph::{minimum_spanning_tree, shortest_path, Graph, GraphRepr};

let mut g = Graph::new(GraphRepr::AdjacencyList);
g.add_node_with_properties("London", [(
    "kind".to_string(),
    graph::GraphPropertyValue::String("city".to_string()),
)].into_iter().collect());
g.add_edge("London", "Paris", 300.0);
g.add_edge("London", "Amsterdam", 520.0);
g.add_edge("Amsterdam", "Berlin", 655.0);

assert_eq!(
    g.edge_properties("Paris", "London").unwrap().get("weight"),
    Some(&graph::GraphPropertyValue::Number(300.0))
);

assert_eq!(
    shortest_path(&g, "London", "Berlin"),
    vec!["London".to_string(), "Amsterdam".to_string(), "Berlin".to_string()]
);

let mst = minimum_spanning_tree(&g).unwrap();
assert!(!mst.is_empty());
```

Graph, node, and edge property bags are cloned on read. The canonical edge
property `weight` is kept in sync with `edge_weight` and weighted algorithms.

`edges()` returns each undirected edge once as `(smaller_endpoint,
larger_endpoint, weight)`, including diagonal self-loops. It sorts by weight
using `f64::total_cmp`, then by both endpoints. This contract is the same for
both representations, regardless of node insertion order. For example, adding
`("z", "a", 0.0)` yields `("a", "z", 0.0)` in either representation.

## Checked shortest paths

Stored weights must be finite and nonnegative for Dijkstra. The legacy
`shortest_path` function keeps its `Vec<String>` signature and returns an empty
vector if a stored edge violates that precondition or if every route's computed
distance overflows. The existing `try_shortest_path` keeps its
`Result<Vec<String>, InvalidPathWeight>` signature: it reports invalid weights
and preserves the historical empty-vector result for overflow or disconnection.
Use the additive `try_shortest_path_with_overflow` API to distinguish
`InvalidPathWeight`, `DistanceOverflow`, and a missing or unreachable route:

```rust
use graph::{try_shortest_path_with_overflow, Graph, GraphRepr, ShortestPathError};

fn main() -> Result<(), ShortestPathError> {
    let mut graph = Graph::new(GraphRepr::AdjacencyList);
    graph.add_edge("A", "B", 1.0);
    let _path = try_shortest_path_with_overflow(&graph, "A", "B")?;
    Ok(())
}
```

The query checks all stored edges before endpoint shortcuts. It does not reject
weights during mutation; the infallible add APIs remain source compatible.
Minimum spanning trees continue to accept negative finite weights. Dijkstra
skips candidate sums that become infinite, then uses topology-only reachability
to distinguish overflow from an unreachable destination. A finite alternate
route is returned. The new checked function's error type distinguishes invalid
weights from overflow; the legacy vector-returning function keeps returning an
empty vector for either. WASM `shortestPath` and existing checked
`tryShortestPath` preserve their result behavior, including an empty array for
overflow. The additive WASM `tryShortestPathWithOverflow` reports the distinct
overflow error.

The verification suite uses the repository's seeded property engine and
byte-replayable fuzz engine. Property seed `0xD70010012026` generates 512
four-node graphs with each edge absent or weighted 0, 1, or 2, then checks both
representations against Floyd-Warshall for every ordered pair. Fuzz seed
`0xD70010022026` runs 2,048 mutations of bounded graph bytes. Its adapter reports
semantic input categories; it does not claim native source-branch coverage. A
bounded SAT miter checks all 64 three-node graphs with each edge absent or weighted
0, 1, or 2, in both representations and all nine ordered queries, enumerating
simple direct and one-middle paths. It replays SAT witnesses and includes a
wrong-cost control. UNSAT answers are bounded CDCL results, not certificate-checked
E5 proofs.

## Building and Testing

```bash
cargo test -p graph -- --nocapture
```
