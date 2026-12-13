---
category: Rust
---

# A negated guard's false branch uses the child's true facts

Branch extraction swaps outcomes under `not`. For `not (< x k)`, the true
branch satisfies `x >= k` and the false branch satisfies `x < k`. Do not
assert that a negated guard's false branch has no facts merely because a
compound conjunction's false branch is conservatively empty.
