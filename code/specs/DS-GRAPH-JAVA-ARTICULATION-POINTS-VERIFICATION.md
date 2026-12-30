# Java Graph articulation points — bounded verification

## Source and scope

This warehouse branch starts at `main@cd25f1c959038d253d99e8a5962073ce7cfae4cd`.
Its source pins are `Graph.java@82f78fdb`, `Traversals.java@24149dd8`,
`BUILD@c32a78e7`, `BUILD_windows@4860fde6`, and monolithic
`CHANGELOG.md@3b2c2beb`. Spec-first commit
`adc1f6a0a44d55a2c48d50f0c5f3730d34ca4ce4` precedes
independently reviewed migration
`cdfd33d3be2c82c48836c9fb7c527cf99621a31c`. Its ignored
rendered changelog and tracked parent bytes both have SHA-256
`6ea48da8b7234592d1164013a2539d982bdabe6fdcbf2869a47259002ff87d22`.
The feature adds an isolated static iterative cut-vertex utility,
test-owned model and test registration, a copied-JAR consumer,
README text and one rank-70 shard. It does not edit Graph storage,
Traversals or either BUILD recipe. Complete tested source simulation
`8e36fdd3d1d828524366ab46c8a1e66fa47263fe` has tree
`60861e5e0e1906bb5311c97d06bfaa37bade4c7b`.

## Executed package evidence

- Official Java graph `BUILD` on task-owned checksum-verified
  Temurin JDK 21.0.13.1+2 and Gradle 9.3.1 passed 10/10 test-bootstrap
  cases and `check` (log SHA-256
  `abea6fb19cd014509ee3ac54181b5469c9e14c503dde39ad426438874771b125`).
  The task-owned JDK and Gradle archives were checksum verified as
  `bb8a93f9ae6e7a693b2b721e85dbeff26ae1a77447985a8d7afcdd9c7cf6222e`
  and `b266d5ff6b90eada6dc3b20cb090e3731302e553a27c5d3e4df1f0d76beaff06`.
  The initial system Java runtime lacked `javac`; that failed
  attempt is excluded from passing evidence.
- A test-owned unordered edge table derives cut vertices from
  component counts before and after each candidate vertex deletion,
  without production low-link or Graph neighbor reads. It covers all
  1,024 simple-edge masks of five nodes in both registration orders
  (2,048 graphs), 128 deterministic 24-step node/edge histories,
  and a separate persistent 256-seed ×16-byte action corpus with
  selectable seed and seed/step diagnostics. Fabricated skipped and
  stale outcomes are rejected through the same acceptance predicate.
  Direct cases check null Graph rejection, empty/non-ASCII labels,
  zero-weight edges, self-loop, disconnected isolate, deletion/re-add,
  unmodifiable results and unchanged nodes/weighted edges. A
  12,000-edge path checks iterative depth.
- A controlled source mutant changing root `children > 1` to
  `children > 0` failed finite, direct, replay, byte-corpus and deep
  model tests; the original source was restored byte-for-byte
  (mutant log SHA-256
  `aa163e807e8b681d7d06c8482dcb5dca474115b17e612c00eacb7c88cdb002f6`).
- The JDK21 package JAR has SHA-256
  `8931788908448a8df361aac9407c2b0a2d30a8327b80ab58474261b405d9fb71`.
  A package-owned script copied it into a fresh external directory,
  compiled a consumer against only that JAR, checked the loaded
  utility's CodeSource equals the copied JAR, then checked zero,
  cycle, disconnected loop and removal behavior (consumer log SHA-256
  `35030e115c07474885c7135af954cc4735df73742b634f12f55cfe7faf09a7f5`).

## Global checks, plans and release boundary

On the complete source simulation, compiled scoped/global doc-shard
checks passed with empty logs (SHA-256
`e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855`).
CI-S20 found no new violation, with inherited warnings only (log SHA-256
`dacbc68a29739f3adf9c5381d13d7ea3853b0ec54f5099f2ad5ee39b5f643f47`).
Source-boundary and nonexecuting build-tool corpus checks passed
(log SHA-256 `7f18a34b5c9d08e960c83ae7549337658462b4f76bb466d8da2390c37988a734` /
`7f97a48e62c097445530cbd7224f73e7e7a055553ff97fac28a0bcd60db27ca5`).
The exact stack's human-language corpus guard inherits one failure
in four tests from engram-docs' comment-only mention (log SHA-256
`a19b14426f7598c2817873af7a5567735b374afdf0d910a89fbcdd061491d38b`).
A disposable clean merge of source `8e36fdd3` with independently
reviewed P0 classifier `62a4ae10` produced
`c5e8cd65d778c3cfda49bf636ed5861a733df199`, tree
`ef58dbf252b55a1285c01c2b2fd60d4d0c0ab6cf`. The utility and
detector blobs equal their respective parents; the corpus guard passed
6/6 (log SHA-256
`4d5c9194ee0dd66a1df1bdcc9a7634770743a96f9917942f6eb0d6424362756f`).
That is integration evidence only, not an exact-stack pass or merge.

Normal validated feature-only planning on source simulation against
migration parent `cdfd33d3` found 6,538 packages, one changed and
87 affected, with Java and Kotlin optional build-tool conformance
selected and the other 31 special jobs false; orphan checks passed
(log/JSON SHA-256
`128ba7ce61662353b8a5cd09c1eb3c8fc5365678e36d376f12236622607e963e` /
`096888ac399cf71839f248670f3abcd668ddb249d73fb7ff4106a3369b35e23b`).
Normal combined planning against unchanged fresh `main@cd25f1c9`
found 6,538, two changed and 95 affected; Java, Kotlin and human
corpus were the only three true special jobs, orphan OK (log/JSON
SHA-256
`b4ab9971f3141c771136f526818cd1ec4b99c775cbb07591afe5bb0386c30747` /
`4a05fa7ecd406abdc2dd5de911a6aae2b9686ff2b0ff18dd42207f67b225bed2`).
Java/Kotlin optional selections are known current-main package-closure
false positives: this branch changes neither optional port's direct
source nor fixtures. A read-only integration simulation using the
independently reviewed direct-input selector blob from
`894244c117` produced selector base
`912acdd75118dc07013175c4c58288929b270df3` and combined
candidate `c6fab7607aa809814e411d311122377bf4507e34`, tree
`430d0427d755bf8febfff29c83dd69b4312caec1`. Its normal
validated plan kept 6,538/two changed/95 affected but selected
only human corpus, with optional ports false and orphan OK
(log/JSON SHA-256
`3113fd34c09244ca224eaa2d45d1beabc71d28061f9192585fb6a0d976cab6d9` /
`0b341065d9729545eec7e088dd59976a33c99706b2e33ecb7c2c641743895e8b`).
These planner selections are not executed BUILD results or a merged
selector claim.

The receipt-inclusive disposable simulation
`3568d8fe700cf74d1e62dd70720c560d720380ed` has exact source
parent `8e36fdd3` and tree
`8053ce89f50f028c1f62c853442dd5e98c3c80f1`; only this receipt
differs from the tested source tree. Its normal validated feature
rerun kept 6,538/one changed/87 affected and only Java/Kotlin optional
jobs true, orphan OK (log/JSON SHA-256
`60a38d1fc1146a964eab73c46b1ac84fbbb8e9d7612b0c65da1cdbd70ccf38f7` /
`096888ac399cf71839f248670f3abcd668ddb249d73fb7ff4106a3369b35e23b`).
The clean fresh-main receipt simulation
`574ed590097ed3a91ed49ae301f99525f7e27c2d`, tree
`8053ce89f50f028c1f62c853442dd5e98c3c80f1`, has parents
`cd25f1c9` and `3568d8fe`. Its valid combined plan kept
6,538/two changed/95 affected, Java/Kotlin/corpus true and all other
special jobs false, orphan OK (log/JSON SHA-256
`4375b8a1bf4f4a093b9f8e31670974e2762855ea97187e9d2331aeb6fd9b041f` /
`4a05fa7ecd406abdc2dd5de911a6aae2b9686ff2b0ff18dd42207f67b225bed2`).

No native Windows build ran; unchanged `BUILD_windows` is recipe
evidence only. A finite reachability/vertex-deletion SAT encoding is
feasible, but no solver run or certificate is claimed. Independent
correctness/security review passed at exact staged tree
`4ae248372b674b87ca919ce97286ea73573455ed`, warehouse-only.
Exact implementation commit `9fb098c15295050173830da01e0256d8e939f36b`
passed CI-S19/security review: the full history scan had only eight
generated Codex author/committer mail hits (log SHA-256
`1a0a211caa5e869910ae6757460ef608a1a0775397b4eccaa2c6770e9ce49530`);
private, trigger and open-PR gates passed. One-time reviewed warehouse
upload succeeded, and an independent fresh ls-remote/fetch verified
that exact commit, tree `67c4227839f90e4f640e251847d51457c92c6520`,
source/test blobs and trailers with no remote/local diff. The durable
backlog pin and its docs-only normal plan are recorded separately. PR,
hosted CI, merge and any second queue request are held for the P0
corpus release sequence and the separate optional-selector integration.

The docs-only disposable simulation `8e0b8cdc4ee0b90b9e1153038142d842b5dad102`
has exact implementation parent `9fb098c15295050173830da01e0256d8e939f36b`
and staged metadata tree `01e5cbcab9836537a0b715bc93c589386390b28f`.
Its normal validated plan discovered 6,538 packages, no package files
changed, all 33 special jobs false and orphan checks OK (log/JSON
SHA-256 `a7f7452248695b9d34c42e9df696e28cfeb05a8025860f105c5f613baced84af` /
`c4cf58ae19f587785660b823e9818f9a01725ecad054ce916b5b06c023b9d6f9`).
This is planner evidence, not a package BUILD run.
Independent docs-only review passed at exact staged tree
`59d5e1a5e371270b21a82b4075f123f817865fd9`.
Metadata CI-S19/security scan, warehouse upload and final fresh remote
verification remain pending.
