---
category: Rust
---

# A wire format's numbers belong in one table that every writer and reader shares

The `0xFB` and `0xFC` sub-opcodes were typed separately into each encoder and
decoder, so one wrong number (`struct.set`, #23711) had to be found and fixed
in every crate, and no transcription test could see any of the copies.

What to do: declare each number once (here `wasm_opcodes::GcOp` / `MiscOp`),
check that table against a copy typed from the specification, and have writers
and readers name the instruction. An outside engine is still needed as a second
judge: see "A binary format's opcode numbers must match the published spec".
