---
category: Rust
---

# The capability analyzer reads any Rust identifier named asm as inline assembly

**What went wrong.** `board-vm-session` named its `board_vm_asm::Assembler` variable `asm`. The capability analyzer reported a dozen `CAP002: Banned construct 'inline_assembly'` findings on ordinary method calls, though the crate forbids unsafe code.

**The fix.** Rename the variable to `assembler`.

**What to do differently.** Do not name a Rust binding `asm` in an analyzed crate; run the analyzer before committing a new crate.
