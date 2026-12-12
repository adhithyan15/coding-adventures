---
category: Compiler / VM / language pipeline
---

# A PIF byte KAT catches interning-order drift that kernel acceptance cannot

While restoring the Int PIF generator, the kernel accepted the definition and
equations, but the generated file's digest differed from the reviewed candidate.
The port interned `Int` before `Nat`; the reviewed writer created the `Nat`
name first. That changed serialized IDs and binder records without changing
the checked meaning.

When a PIF output has a reviewed byte identity, retain a literal known-answer
hash alongside kernel/type checks. If it changes, compare the serialized
records and restore the intended construction order. Do not treat the byte
hash as admission authority, and do not weaken the check to kernel acceptance
alone.
