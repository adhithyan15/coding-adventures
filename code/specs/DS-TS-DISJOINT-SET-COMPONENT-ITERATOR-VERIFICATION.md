# TypeScript DisjointSet component iterator verification

Issue #24528. The package source was based on
`main@c1929fc4d83ce06c3659d2fad00028ac75413497`:
`disjoint-set.ts@398b888e180928d9e91cbf0f24d87f30c8ac55db`,
`disjoint-set.test.ts@cfd61d4250617105d160539e3c1c61b025aa8aee`,
`package.json@963e84c9debd2fbe610a4909bc6a8c273518e12f`.
The warehouse branch is
`warehouse/typescript-disjoint-set-components-iterator-main-24528`.
Spec-first commit `a16e211b1c6464043330ee048881570eabac4bb7`
precedes feature commit `4921b93eaf4994f03e7dae28c07833e3d8cd7dda`
(source blob `061671246a64266b877cd35fea663f4d69f79f7c`,
test blob `6afd6bade5dd246c4c53669fa35da03fa82bdbf2`).
Repair commit `23e9072910b742d1c18cbc1eaabd68155fb99939`
restores the unchanged main package/lock blobs (version 0.1.0) and adds a
pre-push dependency-install lesson. Its reviewed remote tree is
`9a03438e6d72bb4f1c71e0964e034f7f28b74c66`.

The new method eagerly captures groups at call time, returns a lazy array
iterator of shallow frozen, detached component arrays, and orders both groups
and members by their first constructor appearance under SameValueZero.
Existing union/find implementations and package exports are unchanged. A
missing-method test failed on the old source with TS2339 before implementation.

## Bounded local evidence

- Node 24.22.3 package `BUILD`: 12/12 tests, measured 100% lines, branches and
  functions across the package source. A test-owned list-of-partitions model
  checks component order and existing primitives across all 1,555 histories
  of length 0–4 from six union pairs. Fixed-seed 5,000-operation and 4,096-byte
  replay also compare snapshots captured before later operations. Direct cases
  exercise empty groups, root-order independence, before-first-pull union,
  frozen arrays, `NaN`, signed zero, `undefined`, empty string, symbol and
  object identity. A fabricated wrong partition is rejected.
- `tools/verify_component_oracle_sat.py`, with pinned Z3 4.15.4.0, checks
  closure equations against a separate list-of-sets oracle for all 64 union
  masks over four abstract elements. A fabricated wrong answer yields a SAT
  witness; correct masks have no mismatch under the bounded encoding. Ruff
  0.14.7 passed. This checks the finite oracle, **not** the TypeScript source
  or arbitrary histories.
- A clean TypeScript Graph dependent `BUILD` passed 137/137 tests and its
  source-mapped coverage scope. The first candidate's version bump to 0.2.0
  had made Graph's clean `npm ci` seek an unpublished pinned 0.1.0 registry
  package (E404). Restoring the unchanged 0.1.0 package/lock made that exact
  dependent BUILD pass. The lesson records this pre-push check.
- `npm pack` produced a 14-file tarball, SHA-256
  `984ee372f18eea453a37c041d970dbc51b0dbfcaf440edc6d55c5b646c66b877`,
  including the new rank 00020 shard and declarations. A fresh external tarball
  install typechecked a strict NodeNext consumer with `skipLibCheck: false` and
  passed a runtime snapshot/frozen-array check. `lessons.py validate` reported
  3,477 shards and zero problems.
- The feature and repair heads received separate independent exact-tree
  security reviews. CI-S19 secret, private-item and trigger checks passed
  before each warehouse push. The remote repair head, tree, source/test,
  unchanged manifest/lock and all commit trailers were read back.

## Release hold

The checkout is non-shallow but sparse. An exact CI-S20 Git-index scan was
attempted with a 50-second bound and exited 124 while waiting for missing
promisor blobs; it gave **no verdict**. Full doc-shard tests require tracked
inputs outside this checkout and were not run. `sync-boundary --check`, corpus,
the normal Go plan and its selected jobs were not run on this exact branch.
Do not treat sparse source checks, a forced hash-all plan, or the independent
SAT oracle as those gates. No native Windows run, hosted CI, registry
publication, PR, or package-wide proof is claimed. Materialize a complete
checkout, run the remaining exact gates, update this receipt, obtain fresh
exact-head review and CI-S19 preflight, then request a coordinator queue slot.
