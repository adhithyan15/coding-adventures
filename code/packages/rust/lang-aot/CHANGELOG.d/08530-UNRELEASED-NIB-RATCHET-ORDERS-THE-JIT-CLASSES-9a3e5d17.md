## Unreleased — the Nib ratchet orders the JIT classes

`gen`'s regression check ranked `interpreted` and `partial-jit` with the failures, so the JIT compiling more (`interpreted` to `partial-jit`) was reported as a regression. They now rank `interpreted` < `partial-jit` < `pass`; only a move down is refused.
