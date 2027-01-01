# @coding-adventures/disjoint-set

A mutable TypeScript disjoint-set (union-find) for tracking equivalence classes
among a fixed set of values. `find` uses path compression, and `union` uses
union by size. Their combined amortized cost is O(α(n)) per operation; setup is
O(n) time and space.

## Example

```ts
import { DisjointSet } from "@coding-adventures/disjoint-set";

const sets = new DisjointSet(["Ada", "Grace", "Edsger"]);
sets.union("Ada", "Grace");

console.log(sets.connected("Ada", "Grace")); // true
console.log(sets.sizeOf("Ada")); // 2
console.log(sets.componentCount()); // 2

// The method captures groups now; pulling from the iterator can wait.
const snapshot = sets.componentsIterator();
sets.union("Ada", "Edsger");
console.log([...snapshot]); // [["Ada", "Grace"], ["Edsger"]]
```

## Semantics

The constructor consumes its iterable once. Duplicate values are ignored using
JavaScript Map's SameValueZero key equality: `NaN` is valid and equals itself,
`+0` and `-0` are the same value, and object keys compare by reference. The
package also accepts `undefined` as an element. Queries involving an element
that was not initialized throw `UnknownElementError`; the original value is
available as its `element` property.

`union(left, right)` returns `true` only when it joins two separate components.
Repeated or already-connected pairs return `false`. Representatives are
implementation details and can change after a merge. The structure is mutable
and synchronous. `componentsIterator()` captures a shallow partition snapshot
when called, then yields frozen, detached arrays when consumed. Components
appear by their first initialized member and members follow constructor order,
regardless of union root selection. Later unions do not change an existing
iterator. Capture uses O(n α(n)) amortized work and O(n) additional space; each
pull is O(1). It does not provide rollback or thread safety.

See [the base specification](../../../specs/DS-TS-DISJOINT-SET.md) and
[component iterator contract](../../../specs/DS-TS-DISJOINT-SET-COMPONENT-ITERATOR.md)
for the complete contracts and validation plans.
