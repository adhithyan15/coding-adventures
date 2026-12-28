# DT00 TypeScript shortest-path sum range profile

For a graph whose stored weights are finite and nonnegative, `shortestPath`
returns the minimum finite-sum route as a node array. It returns `[]` when an
endpoint is absent or no topological route exists. If endpoints exist and a
topological route exists but every route's binary64 sum is `Infinity`, it
throws `RangeError`. A finite alternative wins even when another route
overflows. A same-node query still returns `[node]`.

This policy prevents numeric overflow from being mistaken for disconnection.
It does not claim exact real-number shortest paths: ordinary JavaScript
binary64 rounding remains in effect for finite sums. It also does not change
weight validation or the graph representations' existing edge semantics.
