---
category: Rust
---

# Making a reader strict exposes the callers that were handing it damaged input

The `@import` reader removed every `)` from its media query. A lenient query reader never noticed; a strict one read the truncated query as false and the conditional import was silently never fetched. When a parser starts refusing what it used to tolerate, test each producer of its input with a realistic value, not only the parser itself.
