# TypeScript separate chaining main restack

Issue: #24525. Base: `origin/main@c1929fc4d83ce06c3659d2fad00028ac75413497`.
The old reviewed feature is `warehouse/typescript-separate-chaining-latest-main@f48624c68e2ecbc324743fe9affdc44cc1d3f823`.

## Release order

First split the base `code/packages/typescript/hash-map/CHANGELOG.md` into ranked
`CHANGELOG.d` shards, preserving its exact bytes on reassembly. Register the plan,
Books globs, and tracked aggregate guard in this migration commit. Then replay
the existing separate-chaining API, tests, and dependent builds, preserving their
source behavior. Place its new release note in a ranked shard. Do not delete
historical entries or append to the monolithic aggregate.

## Verification

Verify byte-exact historical projection and the full doc-shard suite from the
committed migration tree. Check the Books tracked aggregate gate and CI-S20.
Run Node 24 hash-map tests and BUILD, dependent hash-set/store/engine builds,
independent model/replay tests, a strict packed NodeNext consumer, source-input
boundary and corpus checks, and the normal Go plan. Record exact source/tree
pins, selected but unrun jobs, and environmental limits. Bounded histories and
finite SAT (where applicable) are evidence, not proof. Independent review of
the final exact commit and CI-S19 preflight are required before queueing.
