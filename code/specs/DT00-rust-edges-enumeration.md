# DT00: Rust undirected edge enumeration

`Graph::edges() -> Vec<WeightedEdge>` enumerates every stored undirected edge
once. A self-loop appears once. Each tuple uses lexically ordered endpoints:
`(min(left, right), max(left, right), weight)`. Storage layout and node insertion
order do not affect the tuple. The result is ordered by `f64::total_cmp` on
weight, then by the first and second endpoint. This specification covers the
current Rust graph API; it does not change accepted edge weights or mutation
APIs. In particular, matrix `Some(0.0)` is a present zero-weight edge.

Verification compares both representations with a separate model built from
raw insertion pairs. The bounded exhaustive domain is all `2^10` subsets of
the ten unordered pairs on four nodes (including loops), two finite-weight
schedules, two node insertion orders, and two representations. A fixed-seed
longer-history test checks repeated additions and last-write-wins behavior.
An external Cargo consumer checks the public API. This evidence does not prove
the contract for all graph sizes or floating-point values; SAT is not useful
for this local endpoint-normalization change.
