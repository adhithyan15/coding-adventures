## Unreleased — stack depth on every path

### Fixed

- `validate` now proves what BVM02 says admission proves: every instruction is
  reached with one stack depth on every path, within `0..=max_stack`. Before,
  the depth followed text order only and a jump changed nothing, so programs
  whose paths disagree were admitted:
  - `PUSH_TRUE; JUMP -3` (each lap pushes one more), and
  - `JUMP +1; PUSH_TRUE; DROP` (the `DROP` pops an empty stack).

  The runtime's own checks stopped both at run time, so memory was never at
  risk. But a board could not refuse them before they started, which is the
  point of admission.
- New error `ValidateError::StackDepthMismatch(position)`. The device still
  reports every refusal as `InvalidBytecode`, so the wire format is unchanged.

### How

- `DepthWindow` beside `BoundaryWindow` keeps the pass linear and its memory
  fixed: 256 depths and 256 pending bits, 288 bytes, for code of any length.
  - Backward jumps compare with the depth recorded at their target.
  - Forward jumps leave a pending depth, which later jumps and the fall-through
    must match.
  - Code after `JUMP`, `HALT` or `RETURN_TOP` takes a pending depth, or keeps
    the current one as an assumption that every later jump into it is checked
    against.

### Tests

- Two oracles:
  - the same rule with unbounded maps, which must give identical results,
    errors included;
  - a worklist data-flow analysis over every reachable path, which every
    admitted program must satisfy.

  They run over 20,000 random programs built to join paths at different
  depths, with and without persistent handles. Every outcome appears more
  than 100 times: accepted, mismatch, underflow, overflow.
- Named cases: both counterexamples above; forward jumps that disagree; a loop
  entered by jumping to its test; code reached only backward.
- Five broken validators each fail the suite:
  - fall-through not compared;
  - backward jumps not compared;
  - forward jumps not compared;
  - a 128-position window;
  - every instruction treated as falling through.
