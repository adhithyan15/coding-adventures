---
category: Rust
---

# A Rust byte slice should be hashed directly without calling as_bytes

After switching an artifact assertion from `&str` to the original `&[u8]`, a
test still called `.as_bytes()`. The compiler rejected the method because a
byte slice is already the byte representation.

When the expected value is a `&[u8]`, pass it directly to the hash function.
Use `.as_bytes()` only when starting from a string.
