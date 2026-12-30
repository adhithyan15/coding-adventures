# Go Graph bipartite current-main restack verification

Status: renewed local verification and independent final staged-tree review
passed at `ff3df2a1ec644384fd62f797f556c365176969c7`. CI-S19, warehouse
upload and preflight remain pending. This receipt does not establish a PR,
hosted CI pass, merge, or release.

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
current main. The bipartite entry is additive. A clean complete-tree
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

The inherited exact-branch corpus failure holds release until the P0 fix
lands. Native Windows BUILD, SAT solver, hosted CI and PR outcomes are
unclaimed. Require final exact-tree independent review, CI-S19/security,
durable warehouse remote verification and read-only preflight before queue
handoff.
