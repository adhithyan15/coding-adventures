# DT00T: Main-rooted Go finite Edges parity release prep

## Source pin and scope

This P1 release prep starts on `main@ee48691e18c34f8da1386fcf86b0e6460a726f5b`.
Main has `graph.go` blob `072f5f7f02636c1566eed3cbc567343cb478dad0`,
BUILD blob `4d9f9b33bf4ee66eed6fd96ed9bdd9b403aedab8`, monolithic Go graph
CHANGELOG blob `95b7612da785b3a876345c7bccec1ff7c1bdc347`, and unranked bridge
shard blob `b6efa8c1ce4a2060222ea099d946f3281ede568f`. The monolith SHA-256
is `df5a9bcd393ea7f2f66d90fa5387bc4fac868849b2f6c2696fb6a2faeba4c381`.
The independently reviewed three-commit Edges candidate is
`warehouse/go-graph-edges-parity-latest-main@d04c5d02dd0218e50c74989b1b83401cb4c3a86b`
with implementation `33bd1a960b618f4dd70e8ac981e6be53158ce15c`.
Its Graph blob `ed8a445b759b0e0bef1ceab7087cd97b85c29694` differs by the
single matrix `Edges()` endpoint canonicalization hunk; the independent test
blob is `464bf00429f79a986deb1c7697500972e17c1394`. The later reviewed
iterator-stack integration is
`warehouse/go-graph-edges-parity-neighbors-stack@9fc63e6da507ea731b08beed8786b15d24f4f129`.
This main-rooted branch carries only the Edges fix, without snapshot iterator
APIs or historical warehouse metadata. The old candidate's DS backlog row
conflicts with main, so resolve that single row from current evidence rather
than replaying it.

## Changelog prerequisites

Before feature source, migrate the tracked monolith to strict ranked shards in
a separate reviewed commit. Its rendered SHA-256 must equal the original
monolith byte for byte. The existing unranked bridge file was absent from the
monolith: retain its full blob in parent Git history and do not include its
bullet in the byte-exact migration. In a second reviewed changelog-only commit,
rehome the bridge bullet under a strict rank; remove only the duplicate
`# Unreleased\n\n` wrapper supplied by `_meta.md`, and verify the remaining
bullet bytes against the old blob. Do not call the transformed whole file
byte-identical. Add the Edges feature shard at a later rank. Update only the
needed current-main doc-shard plan, ignore, whitespace and CI-S20 baseline
metadata; rerun global checks after each migration step.

## Finite contract and gates

Canonicalize endpoints before constructing matrix `WeightedEdge` values.
Finite results match adjacency-list endpoint orientation and weight/endpoint
ordering across both node registration orders, without changing state or the
sequential Graph API. Preserve self-loop and zero-means-default behavior.
Non-finite weight total ordering is separate work, with no proof claim here.

- Reuse the reviewed one-hunk Graph and exact independent plain-slice test
  blobs, with 64 four-node edge subsets × three nonzero finite weight states ×
  two representations × two registration orders (768 comparisons). Run fixed
  seeds, 30,000x replayable fuzz and the old-source endpoint-order mutant
  through the same parity assertion. Append the fuzz line to Linux BUILD and
  BUILD_windows; native Windows is recipe-only unless actually run.
- Renew official Go vet/race/BUILD/coverage and a strict offline external Go
  module consumer for both representations. Check scoped/global compiled
  shards, CI-S20, boundary/corpus and normal validated feature-only/combined
  full-tree Go plans. Distinguish planned affected packages from executed
  BUILDs and account for special jobs accurately.
- Apply CI-S19 exact-history, credential, private/trigger/open-PR and remote
  tree/blob/trailer review. Run release preflight against current main after
  the final exact tree. This is a warehouse release-prep branch only while
  the Java edge queue occupies the one-PR release slot.

Finite SAT/SMT encoding of the bounded edge subset and endpoint-order cases
is feasible, but record whether a solver actually ran. The finite model,
fuzz corpus and race run do not prove all floating-point values, all graph
sizes, all schedules or hardware effects.
