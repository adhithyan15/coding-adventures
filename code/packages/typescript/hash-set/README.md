# @coding-adventures/hash-set

This package provides the immutable `HashSet<T>` and mutable hash-set adapters
for the two collision strategies implemented by `@coding-adventures/hash-map`.
The immutable API remains available as before. Mutable adapters retain insertion
order for iteration and use the caller's hash and equality callbacks for key
identity.

## Immutable set

```ts
import { HashSet } from "@coding-adventures/hash-set";

const original = HashSet.fromList(["alpha", "beta"]);
const next = original.add("gamma");
console.log(original.has("gamma")); // false
console.log(next.has("gamma")); // true
```

## Mutable strategies

Provide callbacks that return a uint32 hash and a boolean equality result. Equal
values must have equal hashes. Capacity defaults to 8 and follows the selected
backend's validation and growth rules.

```ts
import { OpenAddressingHashSet } from "@coding-adventures/hash-set";

const tags = new OpenAddressingHashSet<string>(
  (tag) => [...tag].reduce((sum, char) => sum + char.charCodeAt(0), 0),
  (left, right) => left === right,
);
tags.add("release").add("urgent");
console.log(tags.has("urgent")); // true
console.log([...tags]); // ["release", "urgent"]
tags.delete("release");
```

Use `SeparateChainingHashSet<T>` with the same constructor and methods to select
separate chaining instead. Both mutable classes expose `add`, `has`, `delete`,
`clear`, `size`, `toArray`, and snapshot iteration. Duplicate insertion keeps
the original position; deletion followed by insertion appends the value. The
callbacks define membership, so JavaScript edge keys such as `NaN`, signed
zero, symbols, object references, and `undefined` work when the callbacks handle
them consistently. Hash and equality callbacks must not reenter operations on
the same set. Reentrant callbacks throw before a nested operation changes the
set; the guard resets after the error so later operations can proceed.
