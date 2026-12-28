---
category: Rust
---

# A resource bug worked around in one consumer is still live in every other consumer of that engine

### What went wrong

`state_machine::EffectfulStateMachine::process` kept a copy of every step. The
Ruby lexer hit this (#18814: about 600 MB for 1 MiB of source) and worked
around it locally by calling `reset` every few thousand steps. The engine was
left recording by default with no way to stop it. The HTML lexer's tokenizer
held the same engine and kept a trace of its own (#23015: about 322 MiB
retained for 1 MiB of input). The tokenizer's side was fixed by #23704, which
also stopped it stepping the engine; the engine got its off switch,
`without_trace()`, only later.

### What to do

- When a wrapper works around unbounded growth in a dependency, fix the
  dependency too, or file it, and check its other consumers.
- Test a memory bound by measuring retained bytes (a counting allocator in the
  test binary with a per-thread tally), not by asserting that the wrapper's own
  `trace().len()` is zero. The accessor cannot see what a wrapped layer holds.
