---
category: Native extensions & FFI
---

# A native fast path that CI never builds needs a fake that enforces the real validator's rules

`ml-framework-core` sends matrix-ir graphs to an optional Rust extension that
CI never builds, so its parity tests only ever skipped (and were printed as
`ok`). Two graphs were invalid and crashed on any large input: a scalar
`Broadcast` with fewer ranks than its target, and a tensor list whose ids
skipped a number.

Inject the extension, test the Python side with a fake, and make the fake
reject what the real validator rejects (dense tensor ids, equal broadcast
ranks, declared output shapes). Then build the extension locally at least once
and run parity: `cargo build --release -p matrix-rust-python`, copy
`libmatrix_rust_python.so` to `matrix_rust_python.so` in a scratch directory,
and put that directory and the package's `src` on `PYTHONPATH`. A skipped test
is not evidence.
