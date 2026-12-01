---
category: Compiler / VM / language pipeline
---

# Use the PIF prelude's qualified Bool constructors

The PIF prelude declares its boolean constructors as `Bool.false` and
`Bool.true`. Emitting a term with an unqualified `false` or `true` parses, but
the kernel correctly rejects it as an unknown constant.

When generating PIF against this prelude, use the fully qualified constructor
names and run the produced file through the kernel reader before accepting the
fixture.
