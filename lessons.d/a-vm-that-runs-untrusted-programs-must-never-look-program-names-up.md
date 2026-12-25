---
category: Compiler / VM / language pipeline
---

# A VM that runs untrusted programs must never look program names up in ordinary host objects

### What went wrong

The TypeScript Starlark VM used `name in obj` and `obj[name]` for variables,
method tables, dict keys and list indexes. From Starlark source, `"".constructor`
returned the host `Object`, and `d.__proto__.update(...)` polluted
`Object.prototype`. A list index was checked only with `<` and `>=`, which are
both false for a string, so `[]["constructor"]` passed the bounds check.

### What to do

Read only own properties, write with `Object.defineProperty`, require
`Number.isInteger` for indexes, make every non-dict value opaque, and test each
lookup path with `__proto__`, `constructor` and `toString`.
