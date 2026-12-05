---
category: Rust
---

# Parenthesize Rust casts before less-than comparisons

Rust can parse `value as usize < limit` as a generic argument list instead of a
comparison. Parenthesize the cast, `(value as usize) < limit`, when comparing a
cast result with `<`.
