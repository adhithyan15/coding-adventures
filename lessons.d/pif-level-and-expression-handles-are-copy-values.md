---
category: Rust
---

# PIF level and expression handles are `Copy` values

The ADL prelude builder cloned a universe `Level` and a type `Expr` handle so
they could be reused in a definition. Clippy correctly reported
`clone_on_copy`: both are small, copyable handles into the writer's tables.

Pass these handles by value when the writer API accepts them. Check whether a
PIF writer handle is `Copy` before adding a clone; this keeps the term builder
free of redundant operations and satisfies the package's warning-free lint.
