# Java Graph bipartite query: bounded verification

Status: independent correctness/security review passed exact staged tree
`1c8089a6ab65d23a9bb637486050f3fc3ce59032` for warehouse-only delivery.
Implementation commit `01e304663509ef5a05e012e82a58213b74a4c286` passed
CI-S19 exact-history/security review and independent fresh remote fetch at
`warehouse/java-graph-bipartite-main`; its tree is the narrow-reviewed
`ff1b0ce5435b74736d5c8eb30ce821f2f3719960`. Metadata CI-S19/final
remote, hosted CI and merge remain pending. The queued P0 corpus correction
and separate optional-port selector fix are release prerequisites.

The durable backlog pin and this receipt passed independent exact-tree review
at staged tree `3cc517ede65a67f6dc946ce8b4911f5d6e522258` for warehouse-only
delivery. Metadata CI-S19 and final remote verification remain pending.

The task branch `warehouse/java-graph-bipartite-main` starts at
`main@104df525845869d26a9fb5854dafe4d95692ba35`. Priority commit
`eb92d6e8cd847f7a397caa1b3b05c9e5ab3571f9` and spec-first commit
`1f81eefdba891ad9a35f6210e6f3009d1c21f622` were independently reviewed
before source. The separate changelog migration commit
`918b8430e137431470904cb3edf724ab6b9d0dde` has reviewed tree
`76da78318651be447cd359f9145917b97b3d48b8`. Its four historical shards
and `_meta.md` match a prior independently reviewed migration; the tracked
parent monolith and ignored rendered view are byte-identical at SHA-256
`6ea48da8b7234592d1164013a2539d982bdabe6fdcbf2869a47259002ff87d22`.
Compiled scoped/global shard checks passed (empty log SHA-256 `e3b0c442`), and
CI-S20 found no new violation, with inherited stale warnings (log SHA-256
`dacbc68a29739f3adf9c5381d13d7ea3853b0ec54f5099f2ad5ee39b5f643f47`).

The seven package paths in complete source sim
`70f60e28a98118bd58d706d6bbc654570a41f9cb` at tree
`e3c5f3ab78cf85f314c849eeec86bebfa11f6f4d` match the staged package
blobs. `Graph.java`, `Traversals.java`, the public `TraversalGraph` interface,
and both BUILD recipes are unchanged. `Bipartite.isBipartite(Graph)` uses a
nonmutating iterative queue over concrete undirected Graph neighbors; it
colors all components, treats zero-weight edges as present, and rejects
self-loops and odd cycles. Its ranked shard uses 00060 to leave the queued
Java edge-identity rank 00050 distinct. No null-label or concurrent-mutation
behavior is claimed.

The test-owned model stores String nodes and unordered edges independently of
Graph reads and brute-forces all two-color assignments. It checks 1,024
simple K5 edge masks in two node-registration orders (2,048 finite cases),
with zero and unit weights, plus 128 seeded histories ×24 steps and a separate
256-byte-seed ×16-step corpus. `JAVA_BIPARTITE_FUZZ_SEED=91` replay passed
(log SHA-256 `0240b413`). The same acceptance predicate rejected fabricated
extra-cycle, skipped-edge and stale-after-write outputs. Each model acceptance
also compares Graph nodes and weighted edges before and after the query.
Direct tests cover empty, isolate, disconnected, empty/non-ASCII labels,
zero-weight, odd/even, self-loop, deletion/re-add and null argument rejection.
A 12,000-edge chain exercises iterative depth. A controlled `==` to `!=`
source mutant failed five tests, including finite and byte corpus checks
(exit 1, log SHA-256 `d1d87b5a`); source was restored before the final BUILD.

A checksum-pinned task-owned Temurin JDK 21 and Gradle 9.2.1 ran the package's
exact Linux BUILD: all 11 tests passed (log SHA-256
`f3f78ed96b8e576bf7869bd051d4d129d5cc97dd1b8d89084b30203cc4963c27`).
The JAR task passed (log SHA-256 `e63763cb`), and a separate copied-JAR
consumer verified class loading from the copied artifact, then checked
empty/isolate, zero-weight path, odd cycle, edge removal and self-loop behavior
(log SHA-256 `b0dcf08f`). `BUILD_windows` has the same Gradle test/check recipe
but did not run on native Windows. No package publication is claimed.

On the complete source sim, compiled scoped/global doc-shard checks passed
(empty SHA-256 `e3b0c442`); CI-S20 found no new violation (log `dacbc68a`).
Source-boundary synchronization passed (log SHA-256 `7f18a34b`), and the
non-execution build-tool corpus validated 210 cases/328 files (log `7f97a48e`).
The exact-stack human-language corpus guard failed 1/4 on the inherited
engram-docs comment-only mention (log SHA-256
`79229f9b422b743a3ad202cc121dc62bd9c776740a4773405880385af3f966ca`).
This is a release hold. A disposable integration merge commit
`1d53d9afca9de70a1f19b80d2aa188345ce50f89` with parents exact source
sim `70f60e28` and independently reviewed remote P0 corpus fix
`62a4ae10442c7fea45c9475d327f90254108954f` has tree `dc5a9468`.
The Java utility blob matches the source parent and the detector blob matches
the P0 parent; the human corpus guard passed 6/6 (log SHA-256 `ab5827fc`).
This is simulation evidence, not an exact-stack or merged-main PASS.

A receipt-inclusive disposable sim `0e2aaf33aa35e79895e8ac0e718ce5e37085c387`
(parent exact source sim `70f60e28`) has tree `c1894e7a837641431c09f860b250b63bf01e341d`;
its seven graph-package blobs match that fully tested source sim. The normal
validated feature-only plan against actual migration parent
`d1accc2cb1d7db0410a46777367b94c2ecab2fa5` found 6,538 packages,
1 changed/87 affected, orphan checks OK. Java and Kotlin optional build-tool
conformance were the only two true special jobs (2/33; log/JSON SHA-256
`7e548206` / `1c2c9d2b`). This is the current-main package-clause selector
false positive, not a dependency cost of the bipartite query: the registry
blob is the old pre-fix `8e8d6a34`. In a separate disposable simulation,
parent `dd6dbfe3cac75a36239bb38dc4a12d7e4ea112ab` applied only the
previously reviewed direct-path selector delta (registry blob `016926be`),
then child `5303d3727f315e07cedb4251c20e7957046b0708` applied the identical
Java package blobs. Its normal feature-only plan found the same 6,538/1/87
and all 33 special jobs false, orphan checks OK (log/JSON SHA-256 `86638fce`
/ `0ef5ec4e`). That selector fix is not in this feature branch or current
main. A normal validated combined plan against fresh
`main@9f8f2798a59229d75d2b97f9554ae24f99dc265b` found 6,538 packages,
2 changed/95 affected, Java/Kotlin optional conformance and human-language
corpus true (3/33), orphan checks OK (log/JSON `bc8eb06a` / `495aff62`).
There is no scoped overlap in 151 changed main paths and the read-only
merge-tree is clean at `cbb29372`. Plans select jobs; they are not executed
BUILDs or hosted CI results.

After independently verified implementation upload, a separate docs-only
sim `d3670d80ee84f0235dc4733415b3a70e6476cbc6` used that exact
implementation commit as its parent. Its tree
`896f1f2f425e0e154b0ce5adb3e0233fd5c1cb5d` matches the staged backlog
and receipt before this plan account. The normal validated metadata plan
found 6,538 packages, no package files changed, nothing to build, all 33
special jobs false, and orphan checks OK (log/JSON SHA-256 `1abea169` /
`01236214`). This is a planner result, not an executed BUILD or hosted CI.

A finite two-coloring SAT encoding is feasible, but no solver or certificate
ran. The model, replay, corpus and depth checks provide bounded evidence, not
an unbounded proof. The implementation CI-S19 scan yielded only eight
generated Codex author/committer email hits (log SHA-256 `1a0a211c`);
private, branch-trigger and open-PR gates passed before the reviewed
warehouse upload. PR and merge remain pending. No second queue request is
made while the P0 corpus request is open.
