---
category: Compiler / VM / language pipeline
---

# A type in `Type 0` is passed to polymorphic PIF helpers at universe one

The first `Adl.ite` behavior test applied the helper at universe level zero
because the test value was `Bool`. In the PIF prelude, `Bool` is a type in
`Type 0`, whose sort is `Sort 1`; the kernel rejected that universe mismatch.

Apply the helper at `succ zero` for `Bool`, `Nat`, and `Option Bool`. When a
polymorphic PIF function takes a type as an explicit argument, choose the
universe from that type's sort, not from the type's own universe index.
