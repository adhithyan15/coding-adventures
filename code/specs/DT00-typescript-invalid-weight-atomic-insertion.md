# DT00 TypeScript invalid-weight insertion atomicity

## Scope

This specification covers `Graph.addEdge(left, right, weight, properties)` in
`code/packages/typescript/graph`. It closes the `DS-GRAPH-TS-INVALID-WEIGHT-
ATOMIC-INSERTION` queue item only. It does not define the queued
`DS-GRAPH-TS-WEIGHT-DOMAIN-CONFORMANCE` behavior, alter weight acceptance for
negative or infinite numbers, or change graph semantics in other languages.

## Contract

`addEdge` validates its positional weight before mutating graph state. If the
weight is a non-number runtime value or `NaN`, it throws the existing
`Error("Edge weight must be a number")`. The failure leaves all observable
graph state equal to its pre-call state, including node membership and order,
edge membership and weights, and graph, node, and edge property bags. This
applies whether zero, one, or both endpoints already exist and whether the
requested edge is new or duplicates an existing edge. It applies to adjacency
list and adjacency matrix representations.

Weight validation retains its established precedence over edge-property
processing. Rejected weights do not read, spread, or merge the supplied edge
property bag. Valid weights retain the existing property merge behavior and
existing accepted numeric domain; this specification does not add finite or
nonnegative checks. Existing successful `addEdge` behavior, including
implicitly adding missing endpoints and canonical `weight` property storage,
remains unchanged.

## Verification boundary

Tests compare complete observable snapshots before and after rejected calls in
both representations, including cases with two missing endpoints, one missing
endpoint, two existing endpoints, and a duplicate edge. Property bags are
included in the snapshot. A test-only faulty implementation matching the
pre-fix mutation order must fail the missing-endpoint atomicity oracle, showing
that the oracle detects the previous leak. These bounded tests do not establish
atomicity for arbitrary user-defined getters/proxies on property objects or
concurrent mutation.
