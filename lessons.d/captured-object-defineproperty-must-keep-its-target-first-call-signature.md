---
category: TypeScript / JavaScript
---

# Captured Object.defineProperty must keep its target-first call signature

The Board VM TypeScript client needed a captured `Object.defineProperty`
reference to copy validated fields into a null-prototype record. I used
`Function.prototype.call.bind(Object.defineProperty)`, which is the right shape
for a receiver-based method such as `DataView.prototype.setUint8`, but
`Object.defineProperty` is a target-first function. The bound wrapper treated
the record as `this` and shifted the property key into the target position. The
focused descriptor test failed with `InvalidField` before any package-wide
validation ran.

Capture the `Object.defineProperty` function itself and invoke it with its
documented arguments: `defineProperty(target, key, descriptor)`. Use a bound
call helper only for methods whose receiver is the intended first argument.
Add a focused test that checks the exact copied record and property flags before
running the full package gate.
