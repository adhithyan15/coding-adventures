# @coding-adventures/dynamic-array

A mutable generic array backed by JavaScript array storage, with checked
indexes and explicit capacity growth.

```ts
import { DynamicArray } from "@coding-adventures/dynamic-array";

const values = new DynamicArray<number>({ initialCapacity: 2, maxCapacity: 64 });
values.append(10);
values.insert(0, 5);
values.set(1, 12);
console.log(values.get(0), values.pop());
```

`length` and `len()` report the number of elements. `capacity` reports reserved
slots. `get` and `set` accept indexes in `[0, length)`. `insert` accepts indexes
in `[0, length]`, placing a value before that position. `remove` returns and
removes one element. `pop` removes the final element. `pop` on an empty array,
an invalid index, invalid capacity options, and growth past `maxCapacity` throw
`RangeError`. Failed bounded growth leaves contents and capacity unchanged.

Capacity starts at `initialCapacity` (zero by default) and doubles as needed,
capped at `maxCapacity` (the JavaScript array length limit by default). `clear`
removes all values but keeps allocated capacity. `toArray` returns a copy.
Iteration is a snapshot: the values are copied when `[Symbol.iterator]()` is
called, so later mutations do not change an iterator already acquired.

Node identity and equality are not special-cased; values are stored and
returned as supplied. This package is mutable and is separate from the existing
immutable `@coding-adventures/hash-map` native `Map` wrapper.
