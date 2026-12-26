---
category: Rust
---

# A number typed into both the writer and the reader of a format needs an outside judge

`struct.set` was encoded and decoded as `0xFB 0x04`, which the GC proposal
assigns to `struct.get_u`. Encoder, validator and executor agreed, so every
round trip passed, and a comment even called the swap deliberate. A real engine
rejected every module with a field store (#23711).

What to do: keep each wire number in one table, check the table against a copy
typed from the specification, and also hand real output to an implementation
you did not write (here, `WebAssembly.validate` in Node). A "deliberate
deviation" from a binary format is a defect waiting for its first outside
reader.
