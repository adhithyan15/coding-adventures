---
category: Compiler / VM / language pipeline
---

# A float differential with literal operands tests the constant folder, not the CPU

### What happened

A machine-versus-`clang` differential computed `fdiv double 0.0e0, 0.0e0` with
literal operands. `clang -O0` folded it to the positive quiet NaN
(`0x7FF8…`); the x86-64 CPU makes the negative one (`0xFFF8…`). LangRef leaves
the sign and payload of a new NaN open, so both are right.

### Fix

Pass operands through `alloca`/`store`/`load` when the point is what the
hardware computes, and do not let a program depend on a new NaN's bits.

