# Java graph property ownership helper — release-stack verification

## Exact scope

This preparatory restack starts from independently reviewed
`warehouse/java-edge-release-main@3f035be8a34b8c36f61a5730fa3c6e6ea9dc29ed`.
The edge-identity `Graph.java` blob `3f8e8a27` and baseline `GraphTest.java`
blob `0407d0e9` are byte-identical to the historical helper base `c00fdc99`.
DT00F was recommitted first at `0c3fba43175ba0e4e5fb7feea19131f041258634`
with the actual parent pin. The helper source blob `8d46c647`, test blob
`aecb0450`, and rank-60 shard blob `be9af419` are byte-identical to the old
reviewed candidate `a6530f17`. The spec's six-line depth/visit budget
amendment is likewise preserved. Shared sharding metadata, edge source and
ordinary `Graph` API are unchanged by this helper feature.

`FrozenPropertyValues` is package-private. It recursively freezes supported
scalar, Map, List and Set values, rejects unsupported/cyclic values, caps
depth at 64 and visits at 10,000, and leaves caller-owned collections detached.
This item does not deliver `ConcurrentGraph`, a synchronized owner, detached
owner snapshots, or a public external helper API. The historical owner source
is not transplanted.

## Executed local checks

- Official Temurin JDK 21.0.13.1+2 tar SHA-256
  `bb8a93f9ae6e7a693b2b721e85dbeff26ae1a77447985a8d7afcdd9c7cf6222e`
  and Gradle 8.14.3 zip SHA-256
  `bd71102213493060956ec229d946beee57158dbd89d0e62b91bca0fa2c5f3531`
  were verified against their distribution checksums. The package Linux
  `BUILD` passed 15/15 tests; log SHA-256
  `ef7935d1a84e41130b7d2f36313f7957d5c9ba510e24b77b41e699e6898a1efa`.
  The tests include 256 seeded 64-action nested-value histories against a
  separate tree/scalar model, alias/cycle/unsupported-value and budget cases,
  and an executed shallow-copy negative control.
- `jar` built `graph-0.1.0.jar` SHA-256
  `c3ef07a1b7c36f57492191dbeaf43447512b5f6c1088ffe22746be5b5a649693`.
  A copied-JAR consumer in the package namespace compiled and ran with only
  that JAR on its classpath. It exercised the package-private helper's deep
  detachment/immutability/cycle rejection plus the public edge-identity fix.
  Consumer source SHA-256
  `452da48625b80c348ea512636881fcec3bbf5892228694e2e1148bb2ca680cb7`;
  compile/run log SHA-256
  `8c3f6d3e28a1b8ef9aa9d93699661d0ad2ca38963f08f474763569a79fe48e05`.
  This is a package-local helper check, not a public owner consumer.

## Global gates and limits

Scoped strict TypeScript compilation of the document-shard CLI and its
compiled scoped/global `--check` passed with the new rank-60 shard. CI-S20
reported no new violations; it still warns on unrelated stale Mosaic-era
monolithic baseline rows inherited from the edge release's main merge.
`sync-boundary --check` passed, and `validate-corpus` reported 210 valid cases
across 328 files with no conformance execution.

The disposable full-tree source candidate `fdcd1a596fb77dcf8224b4ebf83c62c9d2b856a4`
had tree `17a8f307`, byte-identical to the staged six-path candidate before
this receipt-only plan account. Normal `-validate-build-files` and orphan
checks remained enabled. The feature-only plan against spec commit `0c3fba43`
discovered 6,537 packages, one changed package and 87 affected in the
prerequisite-closed planning set; this does not mean 87 BUILDs ran. All 33
special jobs were false, including optional Java/Kotlin/Dart/neutral
build-tool conformance and NN49. `feature-plan.log`/`.json` SHA-256 values:
`0b7bc26a0f1663e4333b7a8164053295071d1b9b190c2429cff41e269e340a75`/
`c4d63c6fc90270cda0455fa325de3a567a3888cf7c7ed5fb918fdbf083e30623`.

The combined plan against current main `d93943b1` discovered 6,537 packages,
three changed and 111 affected. All 33 special jobs were true because the
edge release parent still carries the `ci-gates.json` selector fix absent from
main; this is a one-time registry self-change selection, not helper-only CI.
`combined-plan.log`/`.json` SHA-256 values:
`fc35968216e4899d992ba59a7f4ad1f0d265b090379a0850e44ef9faecae210b`/
`af4ac1b95fd36af2f9a26d6bcbb2062885ddc4c29bcc143402a094bced81c638`.
Both plans passed normal orphan validation. The receipt-only account changes
no package or selector path from the simulated source tree.

Independent correctness/security review passed at exact staged tree
`2c57b59fd3238b906b42b1c0e458b287f27d261e`; this review-status sentence
is the sole later edit. CI-S19 and durable remote verification remain pending.
This branch is local
preparatory work while the edge release request runs through #23732; no second
queue request, hosted CI or merge is claimed. No native Windows run or SAT
solver result is claimed. The finite model does not prove all Java object
graphs or concurrent schedules. A real synchronized owner remains a separate
source-backed item after this helper.
