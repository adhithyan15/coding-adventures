---
category: Compiler / VM / language pipeline
---

# A one-pass stack validator must compare depths where paths join, and must be checked against the runtime it vouches for

**What went wrong.** The Board VM validator (`board_vm_ir::validate`) tracked
the stack depth in text order and treated a jump as having no stack effect. It
never compared the depth at a jump's target with the depth arriving there. So
it admitted these:

- `PUSH_TRUE; JUMP -3`: each lap pushes one more.
- `JUMP +1; PUSH_TRUE; DROP`: the `DROP` pops an empty stack.

The specs, the README and a draft paper all said admission proves the depth on
every path. The runtime's per-instruction checks caught both programs, so
nothing was memory-unsafe, and no functional test failed. It was found by
reading the code while asking whether the runtime's checks could be elided for
admitted programs. That would have turned a validator gap into memory
corruption.

**Fix.** Validators that run on small boards keep one linear pass and fixed
memory. Because a jump's reach is bounded (an `i8` offset), a 256-position ring
of depths beside the instruction-boundary ring is enough:

- record the depth at each instruction start;
- a backward jump must match the recorded depth;
- a forward jump leaves a pending depth that later jumps and the fall-through
  must match;
- code after an unconditional jump, halt or return takes a pending depth, or
  keeps an assumed one that every later jump into it is checked against.

**What to do differently.**

1. Test a validator against two independent oracles, not one copy of itself:
   - the same rule with unbounded memory, for exact agreement;
   - the textbook formulation (a worklist data-flow analysis over every
     reachable path), for soundness.

   Generate programs that actually join paths at different depths; a generator
   of depth-neutral pieces never exercises the rule.
2. Check admission against the runtime it vouches for. Run random admitted
   programs and require that none ever hits the error admission claims to rule
   out. That also pins the two hand-kept stack-effect tables (validator and
   runtime) together.
3. Before removing a runtime check "because validation proves it", first prove
   validation proves it, with those tests and their negative controls.

See `code/packages/rust/board-vm-runtime/tests/admitted_programs.rs` and BVM02,
"Stack depth on every path".
