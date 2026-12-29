# Java ConcurrentGraph owner — bounded local verification

## Exact source and scope

This item starts at independently verified
`warehouse/java-concurrent-property-owner-stack@3d3490da5412f016ae94eb843b2ed87e2c9cfe47`.
The source pins are `Graph.java` blob
`3f8e8a27c1b7f82c1bd380e7542117f29c42fc23` and
`FrozenPropertyValues.java` blob
`8d46c64774e74aecb7199b93e87f52c0f3fc0466`.
`origin/main` was `493759559135b6e7918a314e9dc0a46404a3f1ed` and had no
Java-graph scoped edit since the common ancestor. Reviewed DT00G spec-first
commit `52a31b48bb3c80b6d6abf9721d86fa8d2d85c3ea` precedes source.

The new opt-in `ConcurrentGraph` wraps only the current `Graph` primitives,
properties, and snapshot-based traversals. Ordinary `Graph` and the DT00F
helper are byte-unchanged. Copied handles share a private state monitor; each
write clones, mutates, and swaps the Graph reference after success. Property
input is frozen before the monitor. Returned `Graph` snapshots are detached.
The historical `b4913a71` owner and absent weighted/iterator classes were not
transplanted. The fixed package-private failure probe is for verification,
with no caller callback under the monitor.

## Executed local evidence

- Pinned Temurin JDK 21.0.13.1+2 archive SHA-256
  `bb8a93f9ae6e7a693b2b721e85dbeff26ae1a77447985a8d7afcdd9c7cf6222e`.
  Gradle 8.14.3 archive SHA-256
  `bd71102213493060956ec229d946beee57158dbd89d0e62b91bca0fa2c5f3531`
  with `--no-daemon --no-build-cache --max-workers=1 test check jar`
  passed **24/24** package L0 groups: 15 prior and nine new owner groups.
  New checks include 128 seeds × 64 independent nested-map model actions;
  256 finite byte streams × 64 replay actions; 128 four-worker barrier
  histories checked against all admissible serial orders with invocation/
  response precedence; one distinct-thread staggered schedule; impossible,
  skipped-write, shallow-alias, and lock-held callback negative controls.
  Each worker reaches a shared start barrier. The pre-started reader and
  `aboutToLock` latch keep the callback control from passing on a same-thread
  reentrant monitor or an unstarted worker. Exact BUILD log SHA-256:
  `3945e708add742007708e0fa39316dbc8d58174b631523eed17963c1a0b5e31d`.
- The package-owned
  [`verification/check-external-consumer.sh`](../packages/java/graph/verification/check-external-consumer.sh)
  copies the JAR into a fresh directory, compiles the replayable
  [`ExternalConsumer.java`](../packages/java/graph/verification/ExternalConsumer.java)
  with JDK 21 `javac -Xlint:all -Werror`, and runs Graph edge identity,
  nested-property ownership,
  copied handles, detached snapshots, traversal, and weight update.
  JAR SHA-256 `1d46ac883975fd0edadb5678709a4dfd963734a05e9b8c8a16c5c6822ae3ad23`;
  consumer output SHA-256
  `93b33ea9ac971192a2fd1d7ec6734a02a93301a4a260820c96dd9cfd2cccf992`.
  Fixture source SHA-256 `07096dd4fd436df67b0c89cad66eddb307ac1784b179a4178cb18344dd374cd9`;
  script SHA-256 `61ba2ee2d8fa8bd2369a845039d6f7714abad78782babdde5ae7390268d1dd45`.
- The rank-70 changelog shard passed scoped and global checks with a strictly
  compiled `doc-shard-cli`. `sync-boundary --check` passed (log SHA-256
  `7f18a34b5c9d08e960c83ae7549337658462b4f76bb466d8da2390c37988a734`).
  `validate-corpus` reported valid, 210 cases/328 files and zero conformance
  executions (log SHA-256
  `7f97a48e62c097445530cbd7224f73e7e7a055553ff97fac28a0bcd60db27ca5`).
- A disposable complete-tree sim commit
  `a82edbeb5594b0ef01e1483a70113623092e189f` (tree
  `190c9ea50691f1f6b1907f30eb55d0858d230ebc`) held these ten changed
  paths before receipt pinning. The normal validated feature-only Go
  `-emit-plan -diff-base 52a31b48` discovered 6,536 packages, marked 87
  affected, passed orphan validation, and selected zero of 33 special jobs
  (including neutral/Java/Kotlin/Dart build-tool conformance and neural).
  It selected Java and Kotlin package needs without executing their BUILDs.
  Plan JSON SHA-256 `3b3b861ccbf8020b4f338280c5e82b08508ff9d794e5f03c0dd12c49d3e62116`;
  final rerun log `/dev/shm/java-owner-tools/feature-plan-complexity.log` SHA-256
  `0399bfd40641c169095a109c8c2b76e0de0d7018555c48d12f989913bede9a82`.
  The same sim with `-diff-base 49375955` (the selected main) discovered
  6,536 packages, marked 111 affected, passed orphan checks, and selected
  33/33 special jobs because this stacked warehouse history includes a
  `ci-gates.json` self-change from its edge-identity ancestor. This combined
  plan is a release-stack impact account, not the owner feature-only selector
  result or an assertion that 33 jobs executed. Combined plan JSON SHA-256
  `d453abe7a9160eb0adb0dc25f21260eb31be5db19b069bb3bc8f5a7fafcb973a`;
  final log `/dev/shm/java-owner-tools/main-plan-complexity.log` SHA-256
  `f39a7c6555bddceeb96c00c9ec98cda2defe6badf11d0d9cba25b23fb0652b3a`.
  Independent source, test, gate, and security review passed at staged tree
  `c8ad0448d6d66b027f8b45941acca65bd6b8569b`. Warehouse upload,
  remote tree/blob verification, hosted CI, and merge are pending.

## Bounds and release state

The 128 real-thread histories and finite replay/model actions are bounded
evidence, not a proof of all Java schedules, lock fairness, or cache behavior.
Only a monitor-based owner is implemented here; no lock-free variant or
throughput comparison is claimed. A finite SAT encoding of the four-operation
serial-order problem is possible, but no SAT solver is installed in this task
environment and none was run; the independent exhaustive serial search is
the executed bound. No public package publication, hosted CI, native Windows
execution, PR, or merge is claimed. A PR must wait for the edge-identity and
DT00F helper warehouse ancestors to be restacked on a releasable main line.
