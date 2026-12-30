# Go Graph bipartite current-main restack verification

Status: renewed local verification and independent final staged-tree review
passed at `ff3df2a1ec644384fd62f797f556c365176969c7`. The reviewed
implementation was committed, passed exact-SHA CI-S19/security review and
was independently fetched from
`warehouse/go-graph-bipartite-current-main-restack@e7e37cad5bc1de5b84a240cea03158f566b7b5f7`
(tree `603e32f5cf7a894d897498d803ab0c232daffbf5`). The docs-only
release repair passed independent exact staged-tree review at
`aa5b5b40e2c4a6e5f560004136caf133e7deb0b2`; its separate CI-S19/security,
warehouse upload and final remote check were pending at this receipt stage.
This receipt does not establish a PR, hosted CI pass, merge, or release.

## Exact lineage and changed surface

The branch begins at `main@8c166f97d2101c97baced703af671b4c0aac1347`.
The reviewed historical feature is
`warehouse/go-graph-bipartite@62313a626955371fd0476a84fc7cded172316763`
from old main `969cd48a1786e23c11904a2aad0aa9ddf97eea3c`. Both old and
new bases have `graph.go@072f5f7f02636c1566eed3cbc567343cb478dad0`,
`algorithms.go@932f8c4f61dd69cb52fe8a2a36aa905881787421`, and both
BUILD recipes at `4d9f9b33bf4ee66eed6fd96ed9bdd9b403aedab8`. The
restacked algorithm, BUILD/Windows, README, changelog entry and DT00 contract
are byte-identical to the historical reviewed feature. The two model test
files add a separately reviewed same-predicate fabricated-result control.
The old backlog blob was not transplanted: the new current-main row was moved
to a distinct anchor, independently merge-tested against six queued heads.

## Model and package checks

`IsBipartite` visits every component with an iterative queue. The test-owned
Boolean edge table enumerates all 32,768 loop-inclusive five-node topologies,
compares both representations against independent two-color assignment
enumeration, and runs 512 deterministic 40-step histories per representation
with both insertion orders. A replayable native byte fuzz target covers up to
eight nodes. The same model acceptance predicate rejects fabricated extra,
skipped and stale results after an edge mutation. These are bounded cases,
not a general proof or an executed SAT encoding.

The task-local official Linux amd64 Go 1.26.1 archive was verified against
SHA-256 `031f088e5d955bab8657ede27ad4e3bc5b7c1ba281f05f245bcc304f327c987a`.
Focused `go test -run TestIsBipartite -count=1 ./...`, `go vet ./...`, and
`go build ./...` passed. A separate module with a local `replace` imported
the package and passed both adjacency representations, including path,
triangle, deletion and disconnected self-loop checks (consumer output SHA-256
`23c563ef25a1329da7c150682fc82db959a47ca1f8c21b52819921bd31697fea`).
The exact staged source passed `go test -race -count=1 ./... -cover` at 96.0%
statement coverage (log SHA-256 `d832175e3e6c2de517a37c77034ea53609973ff9ab9855505de4c029860b65b6`),
native `-fuzztime=3000x` (log `00d5846de4a65c63e06697217f7d189a7edf22931ee7263b717a0ddb5205e1a3`),
and the unchanged official `BUILD` recipe including all its bounded fuzz
targets (log `4ff6556b12802357b825cb26e2361d0659d28fce69f41558366e979e87034baa`).
`go vet` and `go build` also passed; the build log was empty. These runs use
the local Linux toolchain and do not assert native Windows execution.

## Repository gates and release boundary

The Go graph already has `_meta.md` and `bridges.md` in `CHANGELOG.d` on
current main. The bipartite entry is additive, and the docs-only successor
gives it the CI-S19 queue rule's ranked filename
`00190-GO-BIPARTITE-PREDICATE-932a5b57.md` without changing its bytes.
A clean complete-tree
disposable commit `b39903488768982e5fa23364f2b5bde51d15b2aa` has the
exact staged tree `f7b0804a22597fcbf58a02a9cf4770bf2714fd3e`.
Repository-wide CI-S20 passed with 664 shard directories and inherited stale
warnings (log `59ca9a416381d1dad21e3f97a56821c29f00bea2da214b7c651b74862ea844aa`).
The focused doc-shard CLI TypeScript check and compiled global document check
both passed with empty logs. The whole human-language-data TypeScript build
still fails on inherited paint dependency errors; it is not a claimed gate.
Boundary sync passed 45 tests (log `98c9df4bbcb201019aaced9b613da741d92c966d18e6121b675497f58e7430bc`).

On the exact branch tree, the human-language corpus gate remains 3/4 FAIL
because the engram Download.tsx release comment is misclassified (log
`5fef141558d2708b72deeda901f9f761cd023bc7d95a965aaf6711a2c7530e1a`).
The disposable integration commit `d8dc5cad920006056812af78d2761ca292841183`
has parents the staged commit and independently reviewed P0 corpus fix
`62a4ae10442c7fea45c9475d327f90254108954f`; its tree is
`35d41cbda01a00045acd7bae328779507b5de93d`. Its algorithm and corpus
detector blobs match the respective parents. The integration corpus gate
passed 6/6 (log `1317f63c476e5a85c8307ab6de4847b711a53ee5289e46bf88f43f4d68394273`).
This is a simulation, not an exact-branch release pass.

Normal validated nonshallow package plans used `-diff-base origin/main`,
`-validate-build-files`, `-detect-languages`, and `-emit-plan` on each exact
tree. The feature plan (log/JSON SHA-256 `d08cb5845816a6b5ad7603c4961bef05bbb61d3c0c729dc11b26f1db81dcf8b3`/
`17b547b785e6bda636600360415361331c18ed4a559822a75cf639666696c075`)
found 6,538 packages, one changed and 65 affected; only
`build-windows-recipes` was true among 33 special jobs. The integration plan
(log/JSON `76705f73b7ff78f236c48de70aeaf2262ba1bc25581c7c4d278e58033165304e`/
`17c9369a9c52519c4b7aaf8df37fd35ae7c53679c394594b83458649abd1b90e`)
has the same package counts and selects `build-windows-recipes` plus
`contracts-adj-stdlib`; the `human-language-corpus` selector remains false
for this comment-only detector fix. Both completed without fallback or orphan
validation errors. Windows recipe selection is not native Windows execution.

## Ranked-shard release repair

The implementation remote was independently fetched at the exact reviewed
SHA above. CI-S19's queue preparation rule calls for ranked new shard names;
the docs-only successor renames the old unranked bipartite entry with 100%
content similarity, without touching source, tests or BUILD. The `00190`
rank is absent from current main, the 15 open PR file lists, and the 26
remote `warehouse/go-graph-*` branches inspected (81 ranked shard listings,
whose ranks span `00010` through `00180`). The slug and `932a5b57` digest
come from the heading `Go bipartite predicate`.

A disposable exact-parent metadata commit
`684d6dc2884327d3fa8b1079143752a7236dc2d3` has the precursor staged
tree `18f906f2310d0fed4269b01658d54a4dcc75b844` and reviewed
implementation parent `e7e37cad5bc1de5b84a240cea03158f566b7b5f7`.
CI-S20 again passed (log SHA `59ca9a416381d1dad21e3f97a56821c29f00bea2da214b7c651b74862ea844aa`);
the compiled global doc-shard check was empty. The normal release-from-main
plan (log/JSON `1545f0c78080c74ae2a806e69c3b71fac87448695be7f3771c8c9ebf7ccc5c8b`/
`17b547b785e6bda636600360415361331c18ed4a559822a75cf639666696c075`)
selected 6,538 packages, one changed and 65 affected, with only Windows
recipes true among 33 special jobs. The incremental metadata-only plan
against the implementation parent (log/JSON
`0f97eb0d3f6cfcd41deae4506ace9c76b39a825a97c03b3c683fe7effdf0d4da`/
`e0a6f3211ef6dd2c161038b074bc3e6d21d57de5211b5d0a5bcf14c7188b53a2`)
found one changed and three affected packages, with all 33 special jobs false.
Both plans used validated normal Git-diff mode with no fallback or orphan error.

The ranked metadata tree merge-trees cleanly with the reviewed P0 fix. Its
disposable two-parent integration `ac27921701bbe200cebcb4c9e46b75ca674f69f4`
has tree `33d7462dab987559fc66cc43abc97134ce29ba8d`, unchanged reviewed
graph and P0 detector blobs, and 6/6 passing corpus tests (log
`399098dd1492e1ac4ab2aabb01a348ec67bb564e8b9dc4bb5753b3aa84946c94`).
The combined normal release-from-main plan (log/JSON
`33398e07bcfeb92974e9ac913cf8ab7f65403c6ad31c2ed3a7f3ba8008865639`/
`17c9369a9c52519c4b7aaf8df37fd35ae7c53679c394594b83458649abd1b90e`)
selected Windows recipes and ADJ stdlib only; package counts stayed 6,538,
one changed and 65 affected. This remains simulation evidence, not an
exact-branch corpus pass.

The inherited exact-branch corpus failure holds release until the P0 fix
lands. Native Windows BUILD, SAT solver, hosted CI and PR outcomes are
unclaimed. Require final exact-tree independent review, CI-S19/security,
durable warehouse remote verification and read-only preflight before queue
handoff.
