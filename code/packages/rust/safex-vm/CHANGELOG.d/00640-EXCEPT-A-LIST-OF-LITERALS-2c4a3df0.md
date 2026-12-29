# `except` a list of literals

- `NodeKind::Except` compiles when the excluded side is a literal or a choice
  of literals. The new `product` module builds the child's program times the
  list's keyword trie at compile time; no new instruction.
- Priced in validation before anything is built: states against
  `max_determinization_states` (now read), a bound on instructions against
  `max_instructions`, class ranges against the compile and byte budgets.
- The ambiguity check also checks each side on its own for overlapping
  branches, on the same budgets.
- `except_prefix_traps` and `PrefixTrap` (`SFX-PRIM-010-W`) report a search
  that can find a part of an excluded text.
- Inside a block only plain steps are allowed (`SFX-IR-003`). Not implemented
  (`SFX-M1-001`): any other excluded side, and `except` in a pattern with
  `the same text as`.
- Input generation writes the child and lets the VM reject excluded texts.
- The instruction bounds and lowering work of all blocks are summed over the
  pattern, so blocks that `{0,0}` writes nowhere are limited too.
- The check of each side takes position tests to pass, and says "not analysed"
  when a side with one is not unambiguous that way.
- The warning's trial includes the position tests and windows next to the
  block. `PrefixTrap::returned` is a `Result` whose error, `Untried`, says why
  a block was not tried.
- A trial that finds nothing is repeated without the tests before the block and
  without the windows after it that the excluded text alone cannot judge; if
  that finds a part, the answer is `Untried::ContextDependent`.
- The trials of one call share one `max_compile_steps` budget for the nodes
  copied. Blocks held in place cost nothing and are not reported, and what
  holds them is worked out in one pass.
