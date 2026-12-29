# Go finite Edges parity on the snapshot iterator stack — bounded verification

## Source and scope

This P1 integration starts at independently verified
`warehouse/go-graph-neighbors-iterator-main@0cef8b0b580abc9acf021f3115c99b3d8b17381c`.
Fresh main was `d93943b19d2ac17868d326181dfe52893d71da02`;
both had `graph.go` blob `072f5f7f02636c1566eed3cbc567343cb478dad0`.
The DT00S spec and priority row were independently reviewed at staged tree
`f0e82a7bfb87636a1db23a5f94b6d5f41fe64225` and committed at
`14660ec170`. The one matrix `Edges()` endpoint hunk and independent model
test are byte-identical to reviewed implementation `33bd1a96` on separate
warehouse branch `d04c5d02`. The branch's legacy monolith/unranked shard and
metadata were not transplanted. NodesIterator and NeighborsIterator source,
tests and BUILD fuzz lines remain intact.

## Local evidence

- Official Go 1.26.1 Linux amd64 archive SHA-256:
  `031f088e5d955bab8657ede27ad4e3bc5b7c1ba281f05f245bcc304f327c987a`.
  Focused parity and iterator regressions passed. The independent plain-slice
  oracle checks 64 four-node edge subsets, three finite nonzero weight states,
  two representations and both node registration orders: 768 comparisons.
  Direct tests include equal/negative weights, self-loop, state preservation
  and repeat reads. The old `graph.go` blob was substituted using a Go overlay;
  the same `TestEdgesCanonicalParityAndOrdering` assertion failed on matrix
  endpoint order (mutant log SHA-256
  `436ad9956d031edf2f5e6cb5244c599064b12b22e287285898bdfdaacf7fab73`). Full Linux BUILD passed vet, race, build and all bounded fuzz lanes,
  including the new 30,000x target (log SHA-256
  `3993a7b3e96c85fa72e3a6ace5289a219570ecc18d5254e3f520268199377b1c`).
  A standalone uncached `go test -race -count=1 ./... -v -cover` passed
  at 96.2% statement coverage (log SHA-256
  `78e3954ad0715baf030426edd62cb68a2e0b45ad0dd53cc8a240d170f2917a02`).
  BUILD_windows gets the same new fuzz command but has not run on native Windows.
- A package-owned strict offline external Go module consumer checks
  `GraphSnapshot.Edges()` and `EdgesIterator()` canonical order in both
  representations, detached pre-write iteration and coexistence with both
  snapshot node/neighbor iterators. Fixture source SHA-256
  `e3838257c53c7fad35957c132fe168ab7ef9a52faecfd1a288f70a4b341caa3e`,
  script SHA-256
  `cac4326fe2afa7e69388ad32b460bce36e7ff09ee1a74d6a64d45757afc8fa47`,
  PASS output SHA-256
  `2c5f0f9226b1f37f84f0ccb9133c97c638a1bdd3608169b4cc6038145252a998`. The external module disables Go workspace and module
  network resolution and uses readonly vet/run after tidy.
- The rank-170 strict changelog shard adds only the finite parity account.
  Strictly compiled scoped and global `doc-shard-cli --check` passed; the
  rank-170 filename suffix equals its first-line SHA-256 prefix `fd99abce`.
  CI-S20 reported no new violations (log SHA-256
  `ee6273696508e0ddcb3dea15277288e3655b7f541eb228894f4f4759a6453ab5`).
  `sync-boundary --check` passed (log SHA-256
  `7f18a34b5c9d08e960c83ae7549337658462b4f76bb466d8da2390c37988a734`);
  `validate-corpus` reported valid, 210 cases/328 files and zero conformance
  runs (log SHA-256
  `7f97a48e62c097445530cbd7224f73e7e7a055553ff97fac28a0bcd60db27ca5`).
  Disposable complete-tree sim `5af9ce81587267e1b436712e3bc29926808cbd1b`
  held staged source tree `9b3fbf52841f7498ec43de3d03ebe1ba1d9dd662`.
  Normal validated feature-only plan with `-diff-base 14660ec170` discovered
  6,537 packages, one changed/three affected, passed orphan checks and
  selected only `build-windows-recipes` of 33 special jobs because BUILD_windows
  changed. Log SHA-256
  `72b519b8452f7d511caaba9a0b3d099005262fdae723b1fa26358819d12d13c9`;
  JSON SHA-256
  `56e2d109e3c1e34b6811b8f68d76dc92b4a6d86f0b23d6448ab2f8794783f049`.
  This is package planning, not three executed BUILDs or native Windows.
  With `-diff-base ee48691e18c34f8da1386fcf86b0e6460a726f5b`, the normal
  combined-stack plan discovered 6,537 packages, two changed/11 affected,
  passed orphan checks and selected only `build-windows-recipes` and
  `human-language-corpus` among 33 special jobs. The corpus selection comes
  from stacked repository-input documentation history, not this feature-only
  source diff or an executed corpus build. Combined log SHA-256
  `7f19c022b20e4d9cadb8bf4d0d83fbde45d00d89025817c2d9285c4185f1de75`;
  JSON SHA-256
  `fb4231d2a048a8f8e97f7dcbd70fa109d10c18107a951f73bd440280b7fcd3ae`.
  Independent correctness and security review passed at exact staged tree
  `874ce7eb139a9d55cb5017a9261ba0855d39f93e`; warehouse upload and
  remote tree/blob verification remain pending.

## Bounds and release state

Finite SAT/SMT encoding of bounded edge subsets/order is feasible; no solver
has run. The finite model, fuzz and race runs are bounded checks, not proof
for non-finite weights, all graph sizes, all schedules or hardware behavior.
The stored graph permits non-finite weights; their ordering remains separate
work. Current main advanced to `ee48691e18c34f8da1386fcf86b0e6460a726f5b`
without edits in the Go graph, DT00S or DS backlog paths since the pinned
`d93943b1` main. A merge-tree with the current main still has an inherited
DS backlog row conflict because the iterator warehouse stack diverged from
main; this warehouse item is not release-ready until a later narrow restack.
No native Windows, hosted CI, PR, publication or merge claim is made.
No second release queue request is made while the Java edge release is active.
