---
category: Security boundaries
---

# A captured Array.prototype.slice still lets a hostile array choose the result through Symbol.species

`fuzzTarget` capped a hostile crash's frames with `Array.prototype.slice`
captured at module load, believing that reads by index into a fresh array. It
does not: `slice`, `map`, `filter`, `splice` and `concat` build their result
with `receiver.constructor[Symbol.species]`, an ordinary property of the
caller's array. A security review stored 5,000,000 frames against a cap of 64.

Capturing a method protects the method, not what it asks the receiver. To copy
untrusted data, read `length` once, read each index once (refuse holes, which
consult the prototype chain) and define the elements on an array you created.
