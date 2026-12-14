# Bound expression tree depth: a long operator chain is a diagnostic, not a stack overflow (#21525)

`model f(a: Nat) -> Int = a + a + ... + a` with enough terms aborted the process
("has overflowed its stack") in both lanes: the parser's call-depth guard cannot
see a tree built by a `while` loop, so only the node quota (about 21,800 levels)
stopped it, and the checker's identifier pass, the hardware profile walk and the
AST's recursive `Drop` each overflowed first on a small stack (debug build, 2 MB:
678 terms).

- The parser's left-associative loops (`or`, `and`, `+ -`, `*`), comparison and
  postfix projection loop now track the resulting tree depth (a leaf is 1) and
  refuse with `RecursionDepth` (`W0001`, the code nested parentheses already get)
  once it passes `max_depth` (64 by default, ceiling 128). A chain of exactly 64
  levels is accepted, 65 is refused. A new `expression_depth` helper measures an
  operand with a walk that stops at the cap, so the measurement is bounded too.
  Because the parsed AST is now at most `max_depth` deep, every later recursive
  walk and `Drop` is bounded as well.
- Defence in depth for hand-built ASTs: `ident_expr` gained a depth cap
  (`MAX_IDENT_DEPTH = 256`, W0602) and `check_hardware_profile`'s `MAX_WALK_DEPTH`
  dropped from 4,096 to 256, which fits a 2 MB debug stack.
- `tests/expression_depth.rs` runs `+`, `and` and postfix chains at the limit,
  limit + 1, 1,000 and 30,000 terms, in the pure and `profile hardware` lanes, on
  an explicit 2 MB thread.
- Specs: VER04c (budgets) states the tree-depth rule; VER04w section 12 now gives
  the 256 cap and its true reason (the old "far below a stack overflow" was false
  for debug builds).
