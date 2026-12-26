## Unreleased — Brainfuck ledger: the VM traps off the tape (#22978, #23055)

The ten `bounds-*` cases move from `known-divergence` to `pass` on the VM. On
the JIT they stay `interpreted-fallback` (#22950), now with `matches: true`.
No other cell changes.
