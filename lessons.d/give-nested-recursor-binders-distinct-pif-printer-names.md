---
category: Compiler / VM / language pipeline
---

# Give nested recursor binders distinct PIF printer names

Kernel-valid PIF definitions can still fail the reviewed-file printer check if
a recursor's local binder reuses a name from an enclosing function. The
printer deliberately rejects shadowed binders so the canonical printed form
stays unambiguous.

Use distinct names for the function arguments, outer induction variables, and
inner recursor variables, then run the generated file through the reviewed
printer parser as well as the kernel reader.
