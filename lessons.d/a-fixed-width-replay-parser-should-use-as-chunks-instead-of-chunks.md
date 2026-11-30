---
category: Rust
---

# A fixed-width replay parser should use `as_chunks` instead of `chunks_exact`

A new fixed-width hex decoder split a string into byte pairs with
`chunks_exact(2)`. The package Clippy gate rejected this under
`chunks_exact_to_as_chunks`, so BUILD stopped after tests passed.

Use `slice::as_chunks::<2>()` when the chunk width is constant, and assert the
remainder is empty before mapping the pairs. That makes the expected width
visible in the type and preserves the explicit malformed-input check. Run the
package BUILD after adding replay helpers; a passing test command alone does
not cover the configured lint gate.
