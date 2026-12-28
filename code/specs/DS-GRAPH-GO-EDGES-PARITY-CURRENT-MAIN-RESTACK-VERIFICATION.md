# Go graph finite Edges parity: current-main restack

## Source scope

The reviewed source branch was
`codex/go-edges-parity-current-main@e55011cb2a165ec9d1763cd117c9ee80ee03beff`,
based on `c18942ef804d9298d843eac0a46a6025b90a1e3d`. Current-main
restack base is `d6cee914dcf15674b568f1917e3da620f55bcc56`.
The current-main `graph.go` blob was the same
`072f5f7f02636c1566eed3cbc567343cb478dad0` as at the original base;
no Go graph package file changed between that original base and the new
main. The restack preserves the reviewed `graph.go` blob
`ed8a445b759b0e0bef1ceab7087cd97b85c29694` and the
`graph_edges_parity_test.go` blob
`464bf00429f79a986deb1c7697500972e17c1394` byte-for-byte.

The matrix `Graph.Edges()` path now canonicalizes the two endpoint labels
before appending each edge, matching list output for finite weights and
independent of node insertion order. The existing weight/endpoint sort,
zero-as-default `AddEdge`, and single self-loop emission remain. The graph
is not mutated. Non-finite weight total ordering is a separate concern,
with durable candidate
`codex/go-edges-nonfinite-total-order@3df1bc1dc511e81a60c0a656185c92e54266666a`;
this restack makes no non-finite ordering claim.

## Independent bounded evidence

- Exact-output cases check reverse/nonlexical node insertion, equal and
  differing finite weights, negative weights, self-loops, repeat calls and
  unchanged node and weight state for list and matrix representations.
- An independent plain-slice model normalizes endpoint strings without
  calling graph edge-key helpers. It checks all 64 simple four-node edge
  subsets over three bounded nonzero weight states, both representations
  and both insertion orders: 768 result comparisons.
- Native `FuzzEdgesCanonicalParity` caps input at 64 bytes, five nodes and
  ten possible simple edges. Two committed seeds and Go corpus replay are
  available. The package BUILD runs 30,000 executions.
- A separate external Go module imports the package through a local
  `replace`; for both representations it checks a negative self-loop and
  two equal-weight edges after reverse-lexical node insertion. This is local
  consumer evidence, not registry publication.

A bounded SAT/SMT encoding is possible, but exact slice-model comparisons
cover this finite domain directly. No solver, global proof or hosted CI
result is claimed. The reviewed original branch recorded a mutation control
that restored matrix insertion-order endpoints and failed its focused parity
test. That prior control was not rerun in this current-main restack.

## Local gates

Official Go 1.26.1 was provisioned task-locally in `/dev/shm`. The new
focused parity tests and `FuzzEdgesCanonicalParity -fuzztime=30000x` pass.
The separate module consumer printed `adjacency_list passed` and
`adjacency_matrix passed`. The full package `BUILD` passed vet, build and race-enabled tests at
95.7% statement coverage, plus every declared native fuzz campaign,
including 30,000 executions of the new parity target. Before delivery,
`origin/main` advanced to `466d81d8cd033a57afad711bd3c98a837e942e37`
with no changes in the graph package, DT00, backlog or receipt paths
relative to the restack base. The CI-S19 finishing commit records independent
correctness and security review of the exact committed tree.
