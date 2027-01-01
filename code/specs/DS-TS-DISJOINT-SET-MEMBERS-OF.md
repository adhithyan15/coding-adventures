# TypeScript DisjointSet member snapshot

Issue #24533. Base `main@bb2b8e3cc51fa1fe7106bc0ea6f359055c81ac6d`:
`code/packages/typescript/disjoint-set/src/disjoint-set.ts@398b888e180928d9e91cbf0f24d87f30c8ac55db`,
`tests/disjoint-set.test.ts@cfd61d4250617105d160539e3c1c61b025aa8aee`,
`package.json@963e84c9debd2fbe610a4909bc6a8c273518e12f`.
The package already has a ranked `CHANGELOG.d`.

## API and semantics

Add `membersOf(element: T): readonly T[]` to the existing `DisjointSet<T>`.
An unknown element throws `UnknownElementError` synchronously, including when
the set is empty. For an initialized key, the returned array contains exactly
the keys connected to it when the method is called, each once, in the order
of first occurrence in the constructor iterable. The array is detached and
shallow-frozen: later unions do not change it, while referenced objects are
still the original objects. It exposes neither root identities nor internal
maps. `NaN`, signed zero, `undefined`, symbols, and object keys follow the
existing Map/SameValueZero membership contract. The canonical displayed zero
is the key retained by Map, not a promise to preserve a later duplicate sign.

This is a synchronous snapshot query, not an iterator or persistent view.
Calling `find` during the scan may compress paths, as existing read APIs do;
it must not change connectivity, representatives, union return values, sizes,
or component count. The package version remains its existing unpublished
`0.1.0`, preserving the local TypeScript Graph dependency.

Scanning all initialized values takes O(n α(n)) union-find work plus expected
O(n) Map operations; producing k result values takes O(k) array space. No
thread-safety, concurrent mutation, or deep clone is promised.

## Verification and release boundary

First demonstrate TS2339 against the old source with a test-only call. Then
test empty/unknown, duplicate constructor keys, changed union root, union
after snapshot, frozen array, and every special key above. Use a test-owned
list-of-partitions oracle for bounded union histories and seeded mutation
replay. Require an explicit fabricated wrong-answer rejection. A finite SAT
check, if used, validates the oracle's bounded equivalence, not the TypeScript
implementation or all histories. Run Node 24 package `BUILD`, coverage,
dependent TypeScript Graph `BUILD`, and a strict packed NodeNext consumer.

The release gates are exact CI-S20, full doc-shard suite, sync-boundary,
corpus, and normal Go plan on complete tracked inputs. Linux execution of
`BUILD_windows` commands is not native Windows evidence. An independent
review must cover the exact source tree and every unpublished commit before
CI-S19 warehouse push. Do not request a queue slot until the final reviewed
head passes preflight and selected gates.

The related `componentsIterator` branch `0dda6b62be59e7d16dc114d75337d475ac9361ec`
is a sibling, not an ancestor. Before release, merge-tree both orders with
that branch and record any source/test/changelog conflict; the current-main
versus iterator merge alone does not prove this new delta composes.
