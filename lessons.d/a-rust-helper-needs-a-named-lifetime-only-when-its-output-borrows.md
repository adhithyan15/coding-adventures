---
category: Rust
---

# A Rust helper needs a named lifetime only when its output borrows from input

When the D194 metadata gate stopped returning a borrowed dependency snapshot and
returned only a copied configuration label, its input still used `&'a` after
the function-level lifetime declaration had been removed. Rust correctly
reported an undeclared lifetime during the focused compile.

Keep an explicit named lifetime only when the output borrows from a particular
input. If a helper returns owned or static data, use elided input references so
the signature does not promise a relationship it no longer has.
