# DS-GRAPH-TS-KRUSKAL-DISJOINT-SET: TypeScript Graph Integration

## Scope

The TypeScript graph package implements `minimumSpanningTree` with the public
`@coding-adventures/disjoint-set` package. The graph API, edge sorting, returned
edge objects and iteration order, empty graph behavior, disconnected graph
error, and both adjacency representations remain unchanged.

## Integration contract

Kruskal initializes one disjoint-set element from every graph node. For each
edge in the existing deterministic sort order, it selects the edge exactly
when its endpoints are not connected, then joins their components. The
standalone package's SameValueZero keys must preserve graph node identity for
`NaN` and `undefined`; every edge endpoint is already in the graph's node set.
The package's unknown-element error is therefore not exposed by normal graph
operation. No disjoint-set representative is part of the graph API.

The graph package declares the standalone package as a runtime dependency and
its packed ESM output is consumable from an installed NodeNext project. Build
recipes install and build the dependency before graph tests and packaging.

## Validation boundary

Package tests cover deterministic edge selection, exceptional node keys, and
both representations. A bounded independent forest oracle and a fresh consumer
installing both packed artifacts validate this integration. This contract does
not claim global graph correctness, thread safety, or a proof for arbitrary
inputs.
