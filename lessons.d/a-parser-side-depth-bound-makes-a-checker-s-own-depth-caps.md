---
category: Rust
---

# A parser-side depth bound makes a checker's own depth caps unreachable from source tests

A report said warrant-grammar's `check_hardware` overflowed a 2 MB stack on a 4,097-term
chain. It reproduced only on the commit *before* the fix for issue #21525. On main the parser
already refused any tree deeper than `max_depth` (64, ceiling 128), so no source text could
reach the hardware walk's 256 cap, the identifier pass's 256 cap or the evaluator's 64 cap.
Those caps were defence in depth that no test exercised: putting the walk's old 4,096 cap
back left every test green.

Fix: `tests/hardware_walk_depth.rs` parses a short chain, grafts more `+` nodes onto the
public AST until it is 4,097 and 30,000 deep, and checks each pass on a 2 MB thread in debug
and release. It takes the spine apart iteratively afterwards, since the derived recursive
`Drop` would overflow on its own. A shallow graft that checks cleanly is the negative control.
With the old cap restored, the test aborts with a stack overflow.

Do differently:
- Reproduce a bug report on current main before fixing it.
- When an outer layer (the parser) bounds an input, test each inner guard with a hand-built
  input that bypasses the outer layer. Otherwise the inner guard can regress silently.
