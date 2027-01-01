# TypeScript DisjointSet component iterator

Issue #24528. Base: `main@c1929fc4d83ce06c3659d2fad00028ac75413497`.
Existing package source: `code/packages/typescript/disjoint-set/src/disjoint-set.ts@398b888e180928d9e91cbf0f24d87f30c8ac55db`.

## Interface and order

`DisjointSet<T>.componentsIterator(): IterableIterator<readonly T[]>` adds a
read-only view of the current partition. The method computes its whole
snapshot **synchronously when called**, before the caller asks for its first
`next()`. Consuming the returned iterator is lazy; capturing the snapshot is
not. Each yielded component is a fresh frozen array, not an internal map,
parent link, or size record. Mutating the set after the method returns cannot
change this iterator, including when the mutation precedes its first `next()`.
The method may compress paths while finding current roots, just as `find` does,
but may not change any partition membership or existing public return value.

Constructor input order determines the view. Distinct initialized values
appear once under JavaScript `Map` SameValueZero membership, which equates
`NaN` with itself and both signed zeros, while object keys use identity.
Components are yielded by the earliest initialized member in each component;
within each component, members follow constructor order. JavaScript `Map`
normalizes a stored `-0` key to `+0`; the view follows that canonical key while
preserving its first position. Roots and union argument order cannot reorder
members or components. `undefined` and empty-string values are valid.

For `n` distinct initialized elements, capture uses `O(n α(n))` amortized
find work plus `O(n)` grouping and allocation, with `O(n)` additional space;
iterator pulls are `O(1)` apart from iteration protocol overhead. The returned
arrays are shallow snapshots: mutating an object used as an element changes
that object's own state, not its identity or the captured membership. The API
is synchronous and does not promise thread safety or persistence.

## Verification contract

Direct cases cover empty/singleton, disconnected and merged groups, union
argument order, duplicate constructor values, `NaN`, signed zero, `undefined`,
empty string, symbols, distinct object identities, frozen detached arrays,
and mutation after capture and before first pull. Build a test-owned partition
list oracle that derives component order from its initial member sequence,
independently of production parents and roots. Compare every small union
history and replay fixed-seed/byte-driven mutation histories; force a wrong
result and show the predicate rejects it. Compare both iterator outputs and
existing primitives after each action. A finite SAT check may cross-check the
oracle's equivalence relation, but cannot prove the TypeScript source.

Run Node24 package BUILD/coverage, a tarball-installed strict NodeNext consumer
with `skipLibCheck: false`, and relevant dependent package builds. Preserve
existing APIs and exports. Put the new release entry in one ranked
`CHANGELOG.d` shard; do not render or track an aggregate. Record exact local
gates and missing global inputs in a verification receipt. Independent exact
source/security review and CI-S19 push/preflight are required before queueing.
