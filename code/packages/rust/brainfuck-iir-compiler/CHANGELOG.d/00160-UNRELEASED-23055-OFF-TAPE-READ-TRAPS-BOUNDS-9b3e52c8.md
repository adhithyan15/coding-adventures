## Unreleased — off-tape access is `Trap.Bounds` in `BrainfuckVM` (#23055, BF08)

### Fixed

- Reading a cell off either end of the tape returned `0`, on the interpreter
  and the CIR-bytecode JIT. Both now raise `Trap.Bounds`, and so do off-tape
  writes (which raised an untyped message). `BrainfuckError` now reads
  `trap: Trap.Bounds`.
