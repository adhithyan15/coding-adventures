---
category: Rust
---

# Cargo silently skips LTO when crate-type includes rlib, so measure a staticlib with cargo rustc --crate-type staticlib

The bench firmware sets `lto = true` and `crate-type = ["staticlib", "rlib"]`. Cargo cannot apply LTO to a build that also produces an rlib, and says nothing: the `.a` holds separate, unoptimised-across-crates members with `.llvmbc` sections. A code-size figure summed from it counts functions the linker would drop. To weigh what LTO keeps, build with `cargo rustc --crate-type staticlib`; and remember that an Arduino image linking the two-crate-type `.a` is itself not link-time optimised.
