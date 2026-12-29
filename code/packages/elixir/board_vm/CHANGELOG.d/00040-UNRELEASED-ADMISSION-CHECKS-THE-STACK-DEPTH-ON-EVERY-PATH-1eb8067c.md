## Unreleased — admission checks the stack depth on every path

- Merged the Board VM validator fix (board-vm-ir: the stack depth must agree
  wherever paths join). The native extension maps its new error,
  `StackDepthMismatch`, to `{:stack_depth_mismatch, ip}`; without the arm
  the extension no longer compiled.
- A program whose stack depth differs between paths (a loop that pushes each
  lap, a jump over a push) is now refused by `Asm.assemble`/`Asm.validate`
  before it reaches a board, so no admitted program can overflow or
  underflow the stack at run time. Two simulator tests built such programs
  on purpose to get runtime stack faults; they now assert the refusal, and
  the background-fault test uses a type mismatch, which admitted programs can
  still reach.
- Tests: bytecode_test gains both refusals with their offsets. 7 doctests,
  337 tests, 0 failures; coverage 97.39%.
