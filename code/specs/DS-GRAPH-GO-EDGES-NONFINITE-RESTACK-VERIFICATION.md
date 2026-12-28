# Go graph nonfinite Edges ordering restack

## Source and contract

This item adds only the nonfinite-order delta from reviewed branch
`codex/go-edges-nonfinite-total-order@3df1bc1dc511e81a60c0a656185c92e54266666a`
on top of durable finite parity
`warehouse/go-graph-edges-parity-restack@a90592cefa1bb848acaa976a48e5748b15e2faed`.
Main was `466d81d8cd033a57afad711bd3c98a837e942e37` at selection. The
finite parity code and tests remain in the parent branch; this restack does
not copy the old branch's entire ancestry. The bitwise profile is in
[DS-GRAPH-GO-EDGES-NONFINITE-ORDER.md](DS-GRAPH-GO-EDGES-NONFINITE-ORDER.md).

`Graph.Edges()` maps the raw IEEE-754 binary64 bits of each stored weight to
an unsigned sort key: `^bits` for sign-bit-set weights and `bits | sign` for
nonnegative weights. Equal keys break ties by canonical left then right
endpoint. This orders negative NaN patterns, negative infinity, negative
finite values, negative zero, positive zero, positive finite values, positive
infinity, and positive NaN patterns without floating-point NaN comparisons.
The result preserves stored weight bits and the graph is unchanged. Public
`AddEdge` and `SetEdgeProperty` normalize both signed zeros to the default
weight one, so the signed-zero positions are a comparator property, not a
currently observable public stored-zero case.

## Independent bounded evidence

- A separate plain-slice model compares sign halves and raw bits directly;
  it does not use the production bit-key transform. Twelve nonzero patterns
  include quiet and signaling NaNs of both signs (including distinct quiet
  payloads), both infinities and finite values. All `12^3 = 1,728` triangle
  assignments run through six edge insertion orders, two node orders and
  both representations: 41,472 graph instances. Each checks exact endpoints
  and `Float64bits` twice and checks stored `EdgeWeight` bits afterward.
- A direct comparator assertion checks negative zero before positive zero;
  a distinct public mutation test confirms both signed zeros become weight
  one. Neither claims a public zero-weight edge is currently representable.
- Native `FuzzEdgesNonfiniteParity` caps input at 64 bytes and chooses among
  the twelve patterns, six edge orders and two node orders. Two committed
  seeds and Go's fuzz corpus provide replay. `BUILD` runs 30,000 executions.
- An external Go module imports the package with a local `replace`, checks
  exact bitwise order with negative/positive NaN payloads, negative infinity
  and finite weight in both representations, and checks signed-zero public
  normalization. This is local consumer evidence, not registry publication.
- The earlier reviewed branch recorded a negative control that temporarily
  restored float comparisons and failed its focused NaN-order test. That
  negative control is inherited evidence, not rerun in this restack.

A SAT formulation offers little beyond direct bit-key algebra and the bounded
independent examples; no solver, all-binary64 exhaustive test, global proof,
hosted CI or publication claim is made.

## Local gates

Official Go 1.26.1 was provisioned task-locally in `/dev/shm`. Focused model
checks, 30,000 native fuzz executions, and the separate module consumer
passed. The full package `BUILD` passed vet, build, race-enabled tests at
95.8% statement coverage, and every declared native fuzz campaign,
including 30,000 executions of the nonfinite target. The resulting
`graph.go` blob is `37314e7ccc194854087fc8cc9c664c43b115e1eb`,
identical to the reviewed nonfinite branch source; the test blob is
`5b612696fcce6c9bf018fafed923ab430ab63234` after signaling-NaN
and signed-zero public API controls. The CI-S19 finishing commit records independent exact-tree
correctness and security review.
