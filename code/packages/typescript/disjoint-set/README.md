# @coding-adventures/disjoint-set

A mutable TypeScript disjoint-set (union-find) for tracking equivalence classes
among a fixed set of values. `find` uses path compression, and `union` uses
union by size. Their combined amortized cost is O(α(n)) per operation; setup is
O(n) time and space.

`membersOf(element)` returns a detached, shallow-frozen snapshot of that
element's component in constructor order. It validates the key immediately;
later unions cannot change the returned array. Scanning costs O(n α(n))
union-find work and produces a result of k members using O(k) array space.

## Example

```ts
import { DisjointSet } from "@coding-adventures/disjoint-set";

const sets = new DisjointSet(["Ada", "Grace", "Edsger"]);
sets.union("Ada", "Grace");

console.log(sets.connected("Ada", "Grace")); // true
console.log(sets.sizeOf("Ada")); // 2
console.log(sets.componentCount()); // 2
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
and synchronous; it does not provide iteration, rollback, or thread safety.

See [the specification](../../../specs/DS-TS-DISJOINT-SET.md) for the complete
contract and validation plan.
