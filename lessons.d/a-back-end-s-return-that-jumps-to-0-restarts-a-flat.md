---
category: Rust
---

# A back end's return that jumps to 0 restarts a flat image, and a test that stops at the return hides it

### What went wrong

In a flat `.bin` the entry function sits at byte 0 and has no caller. The 4004
returned with `JUN 0x000`, and MIPS and ARMv7 returned through a link register
that is 0 at reset. All three restarted `main` for ever, repeating its side
effects (#23041). Every test passed: each one stopped just before the return,
stepped a fixed number of instructions, rewrote the image's tail to a halt, or
appended a return trampoline.

### What to do

- Test emitted images **unmodified**, and require the simulator to reach its
  own halt state.
- Check a side effect by counting it (for example, RAM write instructions in
  the trace), not only by the value left behind.
- A test that patches the output or supplies a caller is testing a different
  program from the one that ships.
