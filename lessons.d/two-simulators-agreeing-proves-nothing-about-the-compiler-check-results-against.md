---
category: Compiler / VM / language pipeline
---

# Two simulators agreeing proves nothing about the compiler; check results against an oracle on the source semantics

### What went wrong

An audit compiled small Nib programs and ran them on the behavioural *and*
the gate-level Intel 4004 simulators. The two agreed on every program, which
read as reassurance. Yet four back-end lowerings were wrong: `ADD` ran with a
stale carry, `i < n` used `TCS` (9 or 10, never 0) so `for` loops never exited,
`==` had inverted polarity, and `&` emitted a non-existent `AND` opcode. The
simulators are only a model of the *machine*; an unchanged, shared model
reproduces a compiler's mistakes identically and faithfully.

### What to do differently

- Write the expected value of a test from the **source semantics** (`3 == 3`
  is true, so the then-arm runs), never by reading it back from a simulator.
- For each IR op a backend lowers, run the lowering across the whole small
  input domain (all 256 `u4 & u4` pairs) against a host-language oracle.
- Treat a multi-instruction lowering's *flag preconditions* as part of its
  contract: 4004 `ADD` needs carry clear, and `SUB` also needs carry clear
  (it computes `ACC + ~Rn + (1 - carry)`). A lowering comment that asserts
  what an instruction "yields" (here: `TCS` gives 0 or 10) must be checked
  against the simulator once, with a test, not believed.
- After fixing one backend lane, grep the other lanes (TypeScript, Go, Rust)
  for the same lowering and add the same end-to-end regression programs.
