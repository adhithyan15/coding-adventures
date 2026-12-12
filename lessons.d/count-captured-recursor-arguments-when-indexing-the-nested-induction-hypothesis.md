---
category: Rust
---

# Count captured recursor arguments when indexing the nested induction hypothesis

In a nested `Nat.rec`, the second recursor's successor branch is built under
both the outer successor arguments and the second recursor's major argument.
For `fun a ih b => Nat.rec ... (fun c inner => ih c) b`, the innermost context
is `inner, c, b, ih, a`; therefore `ih` has index 3 and `c` has index 1.

Write out the full binder stack, including arguments captured by the inner
recursor, before assigning de Bruijn indices. A lower index can still be a
well-scoped Nat and fail later as `NotAPi` when used as a function.
