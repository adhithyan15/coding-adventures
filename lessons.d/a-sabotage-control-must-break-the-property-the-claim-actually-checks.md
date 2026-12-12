---
category: Testing & coverage
---

# A sabotage control must break the property the claim actually checks

A Warrant postcondition that applies the same operation to both sides can
remain true under a fault in that operation. For example,
`build(dec(alpha_w(alloc_img(...)))) == alloc_img(...)` is a canonical
fixed-point check: zeroing both occurrences of `alloc_img` still gives one
representation on both sides. The analogous `free_img` postcondition has the
same shape. A `field-zero` control can therefore pass without the claim
detecting the mutated result.

Before adding a sabotage-plan row, inspect the claim expression and ask which
property it asserts. Use the effective `alpha_w` fault to test the abstraction
half of these fixed-point claims; use the `*_img` exact-successor claims and
safety claims to test the operation's output and state behavior. Also check
that the named claim calls the operation targeted by `WARRANT_EVIDENCE_ATTACK`:
`canon_alloc_img` contains `alloc_img` and `alloc_out`, but no `alpha_w` call.
