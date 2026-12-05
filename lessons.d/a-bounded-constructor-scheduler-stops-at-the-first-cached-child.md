---
category: Rust
---

# A bounded constructor scheduler stops at the first cached child

A proposed checker fast path collected a whole nested application suffix before checking
whether the outer head qualified. That made ordinary terms pay an unmetered scan, and a
second version searched from the inner end for cached work, so successively inferred
prefixes replayed already checked suffixes. The fix is to verify the head metadata first,
then walk once from the outer node, charging and bounding each uncached scheduled node,
and stop at the first cached child or nonmatching expression. Treat that expression as
the normal base term and infer it through the ordinary checker. Add an incremental-prefix
budget test; a single long-chain test does not expose repeated suffix work.
