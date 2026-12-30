# Java graph structural edge identity — current-main restack receipt

## Source and scope

This new warehouse branch starts at `main@550e1005e859183978cffd09cc466b5357feb2a3`.
Its old delimiter-key `Graph.java` blob `82f78fdb8106f3df601e4d6a632bbbaec8fd4972`
matches the prior reviewed feature base. DT00E is separate spec commit
`cb2dab688d83c97e7de4883386376f59cc3faaa2`. Separate migration commit
`2e07ab33b8b002f17e6f0cf586df1336b7f42d87` renders the tracked Java
monolith byte-for-byte (SHA-256
`6ea48da8b7234592d1164013a2539d982bdabe6fdcbf2869a47259002ff87d22`),
preserves current-main shared doc metadata and removes its stale CI-S20 row.
Selector commit `894244c117abf557607c934a738fa644f0ef77de`
retains direct paths while removing only optional Java/Kotlin/Dart
affected-package conformance clauses. Its staged tree and registry/test blobs
were independently reviewed. The four Java package feature blobs (source,
tests, README, rank-50 shard) exactly match previously reviewed
`7d3489c0fe13e9ed99b69c7da461650c09b70aed`; complete source simulation
`f307f10b424e446865e208da03f0abf8fcfc65d0` has tree
`f0f7ba60ebce297aa72f808cd3634367f6fdf982`.

The fix replaces only a private delimiter-joined string key with a structural
canonical endpoint pair. Public APIs, package manifests, `BUILD`, and
`BUILD_windows` are unchanged. The old queued release
`warehouse/java-edge-release-main@3f035be8a34b8c36f61a5730fa3c6e6ea9dc29ed`
is a distinct branch and was not edited by this restack.

## Executed local evidence

- Task-owned checksum-verified Temurin JDK 21.0.13.1+2 and Gradle 8.14.3 ran
  the Linux `BUILD`: 10/10 L0 tests passed (log SHA-256
  `c03477a3d593d9457ce0de3b534043bf590667dacfacae5f081f57e24a7bcc54`).
  Both NUL-collision insertion orders, reversed reads, property isolation,
  empty labels, NUL self-loops and independent removal are checked. A
  test-owned nested-map pair model covers all 21 unordered pairs from six
  labels and 256 seeded 64-step histories.
- Explicit `GRAPH_EDGE_REPLAY_SEED=0x5eedbf00` passed the same package recipe
  (log SHA-256 `e966d08126aff8428bdc761a984adad63b5d2d3f5027e99be0958ffdc6edc70d`).
  A separate scratch copy with the exact current-main old-key `Graph.java`
  failed four targeted model/collision controls as intended (log SHA-256
  `79f792b9b1e415f50391827b61a4936b3353b1f38ccb4317b4ac447826fa9de8`).
- Built `graph-0.1.0.jar` SHA-256
  `742a1b7f31480e68de1c32eff5d9b0331922410ab64ab3acc1a1be7fd6cdc531`.
  An isolated consumer copied only this JAR, compiled with `javac --release 21
  -Xlint:all -Werror`, and checked both collision orders, reversed weights,
  independent properties and one-edge removal. Consumer source/log SHA-256:
  `c6ab6448ccc9622a1430ba1a4770a6df1f09886acc647fc30d9ce27cc493fa51` /
  `911617821af09b5b13652f828ac6cd38842688e7c9bd6e8b30f7c35fdb64c9c3`.
- Scoped/global compiled doc-shard checks passed with empty logs (SHA-256
  `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855`).
  CI-S20 reports no new violation (log SHA-256
  `434e5fdbc9df6223021a310fa77daeee7554c7346f9a4ce9fa194b7ffa4a504b`).
  Boundary sync and non-execution corpus validation passed at 210 cases/328
  files (log SHA-256 `7f18a34b5c9d08e960c83ae7549337658462b4f76bb466d8da2390c37988a734` /
  `7f97a48e62c097445530cbd7224f73e7e7a055553ff97fac28a0bcd60db27ca5`).
- The selector's full Go cigates package passed (log SHA-256
  `e2f055d0ffa96708b7a12b9d05b41ec6e0e6d519eb718a851890d75fcbe24758`).
  Its normal validated registry-self plan selected all 33 special jobs once
  (6,538 discovered/16 affected, orphan OK; log/JSON SHA-256
  `89659c7759dd0fc947282ca52a6ebc5077e3a27ccff762e900f34746d1e28b73` /
  `5f7c78fe945b25e34d60a81fcf1b4b6b3e1b540d11f22a8caf5bd93a717205e2`).
  A synthetic Graph-only normal plan using exact reviewed Graph blob
  `3f8e8a27` selected zero of 33 special jobs, including optional ports
  (6,538/87 affected; log/JSON SHA-256
  `154d4dc11e90a504e192b53c61873deb1ec4cb8cf698762cfaebafa4da887f8c` /
  `56502579c34b90eaa742f2b36f91f11eb37878d3bf32167d98f71a598e627ac9`).
  Complete-tree plan simulation `a3852c13595cf5cd6fa8d88c576ea9e6364d1ce7`
  has tree `ae94472c9469ac20b5b81aac5833b14fb80c2fe4`; the staged source
  and backlog blobs are identical, and only this receipt's plan account differs.
  Its normal feature-only plan against selector parent found 6,538/87 affected
  and 0/33 special (log/JSON SHA-256
  `177549c749b9024e0022cf3e634a71ef53ef6a801cf2175622cbcaf23f88e873` /
  `85a4a549c4cb212c33123281bd8a04b0c414bab1c7a2672e31c845d4a8fb5e57`).
  The normal combined plan against actual main `550e1005` found 6,538
  packages, three changed and 111 affected, and selected all 33 special jobs
  once because this branch changes `ci-gates.json` (log/JSON SHA-256
  `a6e252a049239dbb07df3ac6778434f818b4d1049af4c3bc709ba8454cb648e8` /
  `4062ffb12a55a6ceb2e7efff3f21e5740f07a298302f0f30c0aa18df4dfadab8`).
  Both plans passed normal orphan validation. Affected-package closure and
  special-job selection do not mean those BUILD commands ran.

## Limits and release state

The exact current-main stack inherits a human-language corpus guard failure
on an `engram-docs` comment-only mention (log SHA-256
`09be4afe876750c6f8a2760228b5e49fdc5862b5f33c724198984f002a47657a`;
4 tests, 1 failure). The separate reviewed P0 classifier is not merged here;
an independent disposable merge simulation of feature source commit `f307f10b`
and remote-reviewed corpus fix `62a4ae10` is clean. Its merge commit
`818d27e2dc02d72622ca05c53efac5e9d1c0b301` has tree `fb05188e0ee85728212dbd72db1d9c452438715b`,
keeps the Java Graph/test blobs exact, and passes the corpus guard 6/6 (log
SHA-256 `8d743309039e230454a38dd82ce3a172cbb500fd631509de7951d5c67d1bbfd1`).
This is integration evidence only, not an exact-stack corpus pass or merge.
CI-S19 exact-history review and warehouse upload passed for implementation
`9dfb1dee55a4174b5d81f77bcd054da4ea207e48`; an independent fresh
fetch verified the exact reviewed tree `cd17d6df2bda5b5c80cb294474b08e26bbd09a98`.
PR, hosted CI and merge remain pending. The old Java queue request was withdrawn while the P0 corpus fix
waits in the queue; this branch makes no Java request.
Independent correctness/security review passed the exact staged feature tree
`ebdb9f83dcbc739060009afb264aeb08aac3a9da` for warehouse-only delivery.
A separate docs-only backlog pin is undergoing normal plan and review; its
CI-S19 exact-history and remote verification are pending.
The docs-only plan simulation `504f6fd5f31a2189f3d7f5c930ebe87a076178b6`
has actual implementation parent `9dfb1dee` and tree
`f83c65cc53cf84db80b06ec46cae1a0740bea7a7`. Its normal validated plan
found 6,538 packages, no changed or affected package files, all 33 special
jobs false and orphan checks OK (log/JSON SHA-256
`0f0f3bfa6d4c67e8813a66e8fbdad86ebf6d5c113d926a58edcc3061064f53be` /
`d088db96278c735770803d588218377364a64aaefdb10d141c08ac7cac380b82`).
The staged DS row is byte-identical to this simulation; only the receipt's
plan account differs.
Independent review passed the exact docs-only metadata tree
`fbd5d3f5e901d7bcff94c245e3d5e8f2aa100afe`; metadata CI-S19 and remote
verification remain pending.
No native Windows recipe ran. Finite model/replay evidence is bounded; no
SAT/SMT or concurrency proof is claimed. Mutable property values remain
shallow-copied, with owner freezing/concurrent wrapper work separate.
