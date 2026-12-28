# DT00 Rust profile: shortest-path distance overflow

This profile extends the checked Rust shortest-path query from
[`DT00-rust-shortest-path-profile.md`](DT00-rust-shortest-path-profile.md).
It applies to `code/packages/rust/graph` and its Rust-backed WebAssembly
wrapper. The existing JavaScript array contract remains available.

All edge weights are still globally preflighted before endpoint checks and the
same-node shortcut. Invalid weights retain their existing precedence and are
reported as `InvalidPathWeight`. This work adds a separate `DistanceOverflow`
error for a valid graph where the requested target is topologically connected
but no route's computed binary64 cumulative distance is finite. An absent or
disconnected target remains `Ok(Vec::new())`. A finite computed route is
returned even if another route overflows; Dijkstra ignores a relaxation whose
addition produces positive infinity. The query uses Rust `f64` addition and
rounding, not exact real arithmetic. In particular, `f64::MAX + 0.0` and
finite additions below the overflow midpoint that round to `f64::MAX` remain
valid; at the round-to-nearest overflow tie the computed sum is infinite and is
excluded.

The additive `try_shortest_path_with_overflow` API uses a public error enum with
distinct `InvalidPathWeight` and `DistanceOverflow` cases. The latter identifies
the queried start and end nodes. The established `try_shortest_path` signature
continues to return `Result<Vec<String>, InvalidPathWeight>`; invalid weights
remain errors and finite-sum overflow retains its historical `Ok(Vec::new())`
result. The `GraphError` type and all graph storage and ingress APIs remain
unchanged. The legacy `shortest_path` remains `Vec<String>` and returns an empty
vector for invalid weights or overflow. `WasmGraph.shortestPath` retains its
previous behavior. The additive `WasmGraph.tryShortestPath` throws for invalid
weights and returns `[]` on overflow. The additive
`WasmGraph.tryShortestPathWithOverflow` maps both rich
checked errors to JavaScript errors containing the Rust message.

The distinction between unreachable and overflow is established independently
of Dijkstra's finite-distance labels: after finite relaxations are exhausted,
a topology-only reachability check classifies a connected target with no finite
route as overflow. Same-node queries on a valid graph still return the single
node. Whole-graph invalid-weight preflight still precedes same-node and
endpoint checks.

## Verification contract

Native tests exercise both adjacency representations for connected overflow,
disconnected destinations, finite alternate routes, `f64::MAX + 0.0`, a
rounding-to-maximum value below the overflow midpoint, the overflow tie,
invalid-weight precedence, and same-node queries. An independent bounded
simple-route oracle checks topology separately
from finite route costs over a small graph domain, and includes deliberately
wrong overflow/unreachable classifications as negative controls. These checks
are bounded evidence, not a proof for arbitrary graph sizes or all `f64`
inputs. WASM tests pin the old empty-array behavior for invalid weights and
overflow; the checked WASM method is compiled as part of the wrapper tests. An integration test handles both public error variants exhaustively, as an
external consumer must. The repository's old cross-language Rust consumer and
fixture were removed upstream, so this integration test covers the current
public API directly.
