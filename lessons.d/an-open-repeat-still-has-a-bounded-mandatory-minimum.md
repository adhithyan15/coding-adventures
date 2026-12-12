---
category: Rust
---

# An open repeat still has a bounded mandatory minimum

An open-ended repetition such as `{m,}` has no finite upper bound, but it still
expands `m` mandatory copies before matching. A finite repetition cap must
therefore check the minimum `m` even when the upper bound is absent, and reject
an over-limit value before expansion. Test the exact limit and one above it for
both open and finite forms; a parser-depth limit does not bound repetition
width.
