# TypeScript DisjointSet membersOf bounded verification

Issue #24533. Base `main@bb2b8e3cc51fa1fe7106bc0ea6f359055c81ac6d` had source `398b888e180928d9e91cbf0f24d87f30c8ac55db`, test `cfd61d4250617105d160539e3c1c61b025aa8aee`, and package manifest `963e84c9debd2fbe610a4909bc6a8c273518e12f`. Spec-first `f980151ada740759b6e932520846371464b3253f` preceded feature `707a784e9f70ba3f6cadfdbf6e5a4e7271f9890f` and docs `db0d8e01aa74712a98144ed00d97ebdf4d54ec2e` (tree `9fc8a368db6ffb79dabccb9603ca148ebee49e85`). New source blob `eb4fac9f9ad44ce6cd1c757ce207a478f10781b6`; separate test blob `32f50fc34cd7777786e5c5daef847a481455d213`. Existing tests and package version/lock are unchanged.

The synchronous method validates membership, scans constructor-ordered Map keys, compares roots with SameValueZero, and returns a detached shallow-frozen array. Existing union/find and exports are unchanged. A test-only old-source call failed TS2339 before implementation. There is one Map-backed representation.

## Bounded local checks

- Node 24.22.3 `bash BUILD`: 12/12 tests, measured 100% source line/branch/function coverage. Direct cases cover unknown-error key identity, NaN, canonical positive zero, undefined, empty string, symbol, distinct same-shaped objects, root order, frozen array, and saved identities/order after union.
- Test-owned list partitions check 1,555 histories of 0–4 unions from six three-key pairs, 5,000 seeded operations, and 32 fresh eight-key histories of 128 operations with snapshots before subsequent unions. A fabricated extra member is rejected. These finite histories are not proof.
- Z3 4.15.4.0 ran the reviewed sibling `componentsIterator` partition-oracle script for 64 four-node union masks and its wrong-answer control. This checks shared finite partition semantics only; it does not execute or prove `membersOf`.
- Dependent TypeScript Graph `bash BUILD`: 137/137 tests and source-mapped coverage scope passed. The 14-file packed 0.1.0 tarball SHA-256 is `7259bc5de00fb2709eaf4422363dcb0c80cacabcaf0d2507473406c0f0fffda1`; it contains rank00030 and declarations. A fresh external consumer passed strict NodeNext typecheck with `skipLibCheck: false` and runtime snapshot checks.
- Sibling iterator `0dda6b62be59e7d16dc114d75337d475ac9361ec` remains independent. Both `git merge-tree --write-tree` orders against docs head `db0d8e01aa74712a98144ed00d97ebdf4d54ec2e` yield conflict-free tree `5375683c46d81fe412f8a4b8eaf3d1ab31463496` containing both methods and ranks 00020/00030. This is compatibility, not integrated test execution.

## Release hold

This non-shallow checkout is sparse. Exact CI-S20 `changelog_shard_policy.py check --base-ref origin/main` timed out after 50 seconds waiting on promisor blobs (exit 124), with no verdict. Full doc-shard suite, sync-boundary, corpus, normal Go plan and selected jobs were not run on complete tracked inputs. No native Windows, hosted CI, registry publication, PR, or package-wide proof is claimed. Materialize complete inputs, run remaining gates, update this receipt, obtain fresh exact-head review and CI-S19 preflight, then request a coordinator queue slot.
