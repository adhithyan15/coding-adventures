---
category: Rust
---

# Generic budget test callbacks need an explicit error type at the callback boundary

The single-atom look-window comparison used `?` on an integer error inside a
generic callback and returned `Ok(())`. Rust could not infer the callback's
error type: `From<u64>` need not select a unique type. Return
`Ok::<(), u64>(())` in both comparison callbacks. Compile the focused tests
before treating a static review as executable validation.
