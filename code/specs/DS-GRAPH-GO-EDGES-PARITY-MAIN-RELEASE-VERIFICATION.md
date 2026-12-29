# Go finite Edges parity — main-rooted release preparation

## Scope and lineage

This branch starts at `main@ee48691e18c34f8da1386fcf86b0e6460a726f5b`.
The [DT00T spec](DT00T-go-graph-edges-parity-main-release.md) was reviewed
before source. The one-hunk matrix `Edges()` fix has `graph.go` blob
`ed8a445b759b0e0bef1ceab7087cd97b85c29694`; its independent model test
blob is `464bf00429f79a986deb1c7697500972e17c1394`. Both match reviewed
implementation `33bd1a96`. No iterator source, old warehouse metadata,
unranked Edges shard or rendered monolith was transplanted.

A separate reviewed migration commit `abec6106ee` replaced the tracked Go
graph changelog with 13 ranked shards and narrow current-main metadata. The
rendered SHA-256 `df5a9bcd393ea7f2f66d90fa5387bc4fac868849b2f6c2696fb6a2faeba4c381`
exactly equals the parent monolith. The separate bridge normalization commit
`71659cebea` retained the old whole-file SHA-256
`bdf16b4da83fdf7f640ba8f9fc61f1845ae91be7a7b6e5a5fde5989a573218b7`
in migration-parent history, removed only `# Unreleased\n\n`, and verified
bullet body SHA-256 `9dfcedbf60627bae0ccf406f251e4b905ccd33752549e6572fd36437023acd90`.
The Edges change adds a later rank-150 shard. Both prerequisites passed
independent exact-tree, compiled scoped/global shard and CI-S20 review.

## Local verification

- Official Go 1.26.1 Linux amd64 archive SHA-256
  `031f088e5d955bab8657ede27ad4e3bc5b7c1ba281f05f245bcc304f327c987a`.
  The independent plain-slice model checks 64 four-node edge subsets, three
  finite nonzero weight states, two representations and both registration
  orders: 768 comparisons. Direct tests cover self-loops, equal/negative
  weights, repeat reads and state preservation. The old-main Graph source
  overlaid against the same test fails on matrix endpoint order as intended
  (mutant log SHA-256
  `9f7d1ed3e49b977c20b5e3629d356fd33a21a0bc64ad24046249ac7b6877f60e`).
  Full Linux BUILD passed vet, race, build and all count-bounded fuzz lanes,
  including 30,000x `FuzzEdgesCanonicalParity` (log SHA-256
  `ce7e4a0fd265462e95705f6857a29c4261e27bd410bdff3737d621006a209744`).
  Separate uncached `go test -race -count=1 ./... -v -cover` passed at 95.7%
  statement coverage (log SHA-256
  `8ba314b239e6f2b43470a1bbc419b8437cf05fda748bd08f3b586353f37c74f4`).
  BUILD_windows contains the same new fuzz recipe; native Windows is unrun.
- A strict package-owned offline external Go module consumer checks sequential
  and snapshot `Edges()` and existing `EdgesIterator()` tuple order/detachment
  in both representations. It disables workspace and module network access,
  then runs tidy, readonly vet and readonly run. Fixture SHA-256
  `7d96bf1947cf7f1892398eed0c4dc0ba4cd3f477f86ee9588d85b905601acd6e`,
  script SHA-256
  `cac4326fe2afa7e69388ad32b460bce36e7ff09ee1a74d6a64d45757afc8fa47`,
  PASS output SHA-256
  `2c5f0f9226b1f37f84f0ccb9133c97c638a1bdd3608169b4cc6038145252a998`.
- Strictly compiled scoped/global `doc-shard-cli --check` passed after
  regenerating only the ignored local rendered view; rank-150's filename
  suffix `be05f13b` equals its first-line SHA-256 prefix. CI-S20 reported no
  new violations (log SHA-256
  `85bcaf022b04623a9831e678ddd37a82242119251f430113ad570027475b9cb4`);
  its stale Rust/Mosaic baseline warnings are inherited from main. Boundary
  sync passed (log SHA-256
  `7f18a34b5c9d08e960c83ae7549337658462b4f76bb466d8da2390c37988a734`);
  corpus validation reported 210 cases/328 files and zero conformance runs
  (log SHA-256
  `7f97a48e62c097445530cbd7224f73e7e7a055553ff97fac28a0bcd60db27ca5`).
  Disposable complete-tree source sim `d6204b7eac7340f0413297cceed4c5b8672071a5`
  had tree `ab44d69d3f762ce722ae8c0a59589a82ece0ddd4`; the staged tree
  differs from the sim tree only in this receipt's evidence account. Its actual
  bridge parent `af118bd1567a81887f2ab6d35271c920e6138844` has tree
  `5cfe2f46ae436610cd93dbc1d7e4da04c9653c3e`, byte-identical to the
  reviewed live bridge commit `71659cebea`. Normal validated feature-only
  `-diff-base af118bd156` discovered 6,538 packages, one changed/three
  affected, passed orphan checks and selected only `build-windows-recipes`
  among 33 special jobs because BUILD_windows changed. Log SHA-256
  `c541af413a67d8443344fd9251f6ea6588e4600cf367d02b06c546cd1be8f01f`;
  JSON SHA-256
  `b6254aeea86b36fd5a63413ddc4776f3273fd88a08ba9beed657389e7d2fa416`.
  The complete main-rooted stack vs `main@ee48691e` discovered 6,538,
  marked two changed/11 affected, passed orphan checks and selected only
  `build-windows-recipes` and `human-language-corpus`. The latter reflects
  the separate changelog-plan source registration, not the feature-only
  Graph diff or a corpus build execution. Combined log SHA-256
  `059bd427cb8e4bf7f5be23210b4dc018137a35af63428ec5893cbd4b2c50778b`;
  JSON SHA-256
  `0820a589f9423c584df41a9d3648ecdf28c52fd793e609a335d5310ce8cdca84`.
  Affected packages are planning results, not three or eleven executed
  BUILDs. The backlog-only durable-SHA pin has a separate docs-only plan
  account below. Independent correctness and security review passed at exact
  staged tree `6f8fa0febad51cf59eef57171215351e69afbaf6`.
  The feature commit later passed CI-S19/private/trigger/open-PR gates and
  independent remote review; release preflight remains pending.

## Durable implementation and metadata scope

The implementation commit `1751cde08b6482cd55588bfa0593e84a0f84f316`
is durable on `warehouse/go-graph-edges-parity-release-main`; independent
fresh remote fetch matched its reviewed tree
`ae967eb22b547fd4593fb58f42847b4a21fef6bb` and changed blobs. This
metadata update pins that SHA in the DS backlog. The docs-only normal
validated plan used disposable commit `e31844b604` (tree
`c146308d3ed62dfc4175b15aab33b45dcf173413`) with the actual feature
commit `1751cde08b` as its `-diff-base`. It discovered 6,538 packages,
reported no package files changed, passed orphan checks, and selected none
of the 33 special jobs, including `human-language-corpus`. Log SHA-256
`6c2df8432f81881e9a52d5829a8481ace0dafe1cec7437d70a136aa94d20bc7b`;
JSON SHA-256
`4280b1972ec547f913101f7173f8c1d30e5121053f8de08d6aa40de28262288a`.
The final metadata tree differs from that sim only in this receipt's plan
account. This docs-only result is separate from the feature-only and
combined plans above; it does not establish hosted CI execution.

## Bounds and release state

Finite SAT/SMT encoding of these edge subsets and registration orders is
feasible, but no solver has run. The model, fuzz and race checks are bounded;
they do not prove non-finite ordering, all graph sizes or schedules, fairness
or hardware effects. No native Windows, hosted CI, PR, publication or merge
claim is made. This warehouse release-prep branch waits for the Java edge
request to free the one-PR coordinator slot before any queue request.
