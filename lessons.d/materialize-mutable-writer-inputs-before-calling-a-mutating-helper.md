---
category: Rust
---

# Materialize mutable writer inputs before calling a mutating helper

While building a PIF lambda, I wrote `g.lam("e", g.var(2), body)`. Both
`lam` and `var` need a mutable borrow of the same generator, and Rust correctly
rejected the nested borrows (`E0499`).

Create the expression first, then pass it to the mutating helper:

```rust
let e_type = g.var(2);
let value = g.lam("e", e_type, body);
```

When a helper owns a mutable writer or builder, materialize every argument that
also mutates that writer before the outer helper call. This makes borrow scope
visible and keeps construction order explicit.
