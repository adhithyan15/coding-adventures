---
category: Compiler / VM / language pipeline
---

# An accept-anything type on the validator stack hides invalid code from the backend that emits it

The Wasm validator pushed `Unknown` (assignable to everything) for GC
instruction results. `iir-to-wasm` ran `struct.get` and `i31.get_s` directly on
`anyref` values, which real engines reject, and every in-repo test passed
because the only checker it met was that validator (#23709). The fix was a
`ref.cast` in the emitter and real types in the validator.

When a checker cannot type something, make it reject, not accept. Verify emitted
binaries against an independent engine (`WebAssembly.validate` in Node) rather
than only against the in-repo implementation.
