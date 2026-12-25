---
category: Rust
---

# A resource bug worked around in one consumer is still live in every other consumer of that engine

`state_machine::EffectfulStateMachine::process` kept a copy of every step. The
Ruby lexer hit this (#18814: about 600 MB for 1 MiB of source) and worked
around it locally by calling `reset` every few thousand steps. The HTML lexer's
tokenizer wraps the same engine, so it kept the same hidden trace, on top of a
trace of its own (#23015: about 322 MiB retained for 1 MiB of input). Removing
only the tokenizer's visible `trace.push` would have left the engine's copy.

### What to do

- When a wrapper works around unbounded growth in a dependency, fix the
  dependency too, or file it, and check its other consumers.
- Test a memory bound by measuring retained bytes (a counting allocator in the
  test binary with a per-thread tally), not by asserting that the wrapper's own
  `trace().len()` is zero. The accessor cannot see what a wrapped layer holds.
