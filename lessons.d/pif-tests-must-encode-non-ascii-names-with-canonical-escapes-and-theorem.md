---
category: Rust
---

# PIF tests must encode non-ASCII names with canonical escapes and theorem values must prove propositions

PIF's byte grammar is ASCII even though library names may be Unicode: tests must encode
non-ASCII name scalars with canonical `\u{...}` escapes. Also, an inductive helper that
creates a type in `Type` does not yield a proposition, so it cannot be the target of a
`theorem` record. Build a proposition-valued inductive when a test needs a valid theorem
before reaching a later reader rule.
