---
category: Native extensions & FFI
---

# Inline stack-map tables need unaligned element reads at the runtime ABI

An executable section can be aligned while an inline metadata label inside it is not. A table emitted immediately after variable-length instructions can start at any byte offset. A readable foreign pointer therefore does not justify an aligned Rust slice. Copy counted elements with explicit unaligned loads into owned records, preserving all slots and optional-array semantics. Exercise every alignment residue and a real emitted-object consumer; aligned Rust-array unit inputs alone can hide the ABI mismatch.
