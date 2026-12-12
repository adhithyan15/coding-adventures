---
category: Rust
---

# A pinned Cargo executable needs its matching rustc and rustdoc on the same command path

Calling Cargo by absolute path does not select sibling `rustc` or `rustdoc`.
In this workspace Cargo may fail before compiling because its child tool is not
on `PATH`. Export the pinned toolchain directory on `PATH`, or pass explicit
`RUSTC` and `RUSTDOC` paths for each Cargo invocation; treat that failure as
command setup, not as a source or test result.
