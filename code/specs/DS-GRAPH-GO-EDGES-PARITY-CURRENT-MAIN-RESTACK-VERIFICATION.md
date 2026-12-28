# Go graph finite Edges parity: current-main restack

## Source scope

The reviewed source branch was
`warehouse/go-graph-edges-parity-restack@a90592cefa1bb848acaa976a48e5748b15e2faed`,
based on `d6cee914dcf15674b568f1917e3da620f55bcc56`. Its original
reviewed source was `codex/go-edges-parity-current-main@e55011cb2a165ec9d1763cd117c9ee80ee03beff`.
This restack's exact current-main base is
`064c7be0c44106d43486f4045df81a50a93b8515`. The current-main `graph.go` blob is the same
`072f5f7f02636c1566eed3cbc567343cb478dad0` as at the original base;
none of the nine reviewed candidate paths changed between the old base
and this main. The restack preserves the reviewed `graph.go` blob
`ed8a445b759b0e0bef1ceab7087cd97b85c29694` and the
`graph_edges_parity_test.go` blob
`464bf00429f79a986deb1c7697500972e17c1394` byte-for-byte.

The matrix `Graph.Edges()` path now canonicalizes the two endpoint labels
before appending each edge, matching list output for finite weights and
independent of node insertion order. The existing weight/endpoint sort,
zero-as-default `AddEdge`, and single self-loop emission remain. The graph
is not mutated. Non-finite weight total ordering is a separate, unmerged
follow-up on `warehouse/go-graph-nonfinite-edge-order-restack@d0a6731397e57cff353cfb8eb13491133d2c1f26`,
stacked after finite parity; this restack makes no non-finite ordering claim.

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

Official Go 1.26.1 (`linux/amd64` tarball SHA-256
`031f088e5d955bab8657ede27ad4e3bc5b7c1ba281f05f245bcc304f327c987a`)
was provisioned task-locally in `/dev/shm`. From the exact restacked graph
module, `bash -e ./BUILD` passed `go vet`, race-enabled tests with **95.7%**
statement coverage, `go build`, and all eight declared native fuzz campaigns.
The new `FuzzEdgesCanonicalParity` completed **30,000** executions. The
independent 768-comparison slice-model test and directed parity controls
passed in the race-enabled package run. `BUILD` and `BUILD_windows` have the
same command bytes; no Windows execution is claimed.

A separate temporary external Go module imported this checkout through a
local `replace` and checked a negative self-loop plus equal-weight edges after
reverse-lexical node insertion. It printed `adjacency_list passed` and
`adjacency_matrix passed`. This is local consumer evidence, not a tagged or
proxy-installed package. The `BUILD` used isolated task Go cache/modcache/tmp,
`GOTOOLCHAIN=local`, `GOENV=off`, `GOPROXY=off`, and `GOSUMDB=off`.

As of this receipt update, `origin/main` advanced from the restack base
`064c7be0c44106d43486f4045df81a50a93b8515` to
`76d42f0b53e775d20680b85619aabc2d3f9aebf8` on unrelated deploy,
Rust and TypeScript paths; `git diff --name-only` for graph package, DT00,
backlog and this receipt is empty. This receipt makes no hosted CI, merge,
or registry-publication claim. Independent exact-tree review and CI-S19 scan
are required before the warehouse push.
