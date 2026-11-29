---
category: Rust
---

# Host reference tests can use iterator searches to satisfy Clippy

The pool behavior test used a loop that returned the first true element of a
small Boolean array. Clippy's `manual_find` lint correctly preferred
`(0..8u8).find(...)`. The production crate's fixed-loop shape restrictions do
not apply to host-only reference tests; keep the readable independent model and
use the idiomatic iterator form instead of weakening the production rules.

TODO: what went wrong, what the fix was, and what to do differently. Replace this line.
