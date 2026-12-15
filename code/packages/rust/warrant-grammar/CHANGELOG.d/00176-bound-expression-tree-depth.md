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
- The constructs that wrap an already-parsed operand in one node (`=>`, `if`,
  `forall`/`exists`, `match`, `not`, unary `-`, grouping, tuple, list, call
  arguments) measure it first (`Parser::wrapped_depth`), because an operand can
  already be 64 deep from a loop: `a => ` x 60 over a 64-term chain used to parse
  to depth 124 (252 with `max_depth: 128`). Now every parsed expression is at
  most `max_depth` deep, so every later recursive walk and `Drop` is bounded. No
  accept/reject outcome changes for the checker, which already refused those
  trees. Cost is at most `max_depth * nodes` bounded walks, itself bounded by
  `max_nodes`.
- Defence in depth for hand-built ASTs: `ident_expr` gained a depth cap
  (`MAX_IDENT_DEPTH = 256`, W0602) and `check_hardware_profile`'s `MAX_WALK_DEPTH`
  dropped from 4,096 to 256, which fits a 2 MB debug stack.
- `tests/expression_depth.rs` runs `+`, `-`, `*`, `or`, `and`, comparison and
  postfix chains, the four wrapper-plus-chain shapes and a `max_depth: 128` pin at the limit,
  limit + 1, 1,000 and 30,000 terms, in the pure and `profile hardware` lanes, on
  an explicit 2 MB thread.
- Specs: VER04c (budgets) states the tree-depth rule, the operator list now
  includes `-` and comparison, and `RecursionDepth` is described as covering tree
  depth as well as the call stack; VER04w section 12 now gives
  the 256 cap and its true reason (the old "far below a stack overflow" was false
  for debug builds).

**Security-review fix.** A quantifier binder's refinement
(`forall x: T | <expr>. body`) is an expression inside the quantifier, but the
depth bound measured only the body, and the checker's identifier pass
restarted its depth at every refinement.  Twelve nested quantifiers, each
refining its binder with a 60-term chain around the next, parsed and then
overflowed a 2 MB debug stack.  `expression_depth` and the quantifier's
`wrapped_depth` now count every refinement as a child of the quantifier, and
the identifier pass walks refinements at the enclosing depth.  New tests
`a_refinement_chain_counts_toward_the_quantifier_depth` (at the limit and one
past it) and `nested_quantifier_refinements_get_the_depth_diagnostic`
(2, 12 and 20 levels of 60 terms) fail without the fix.

The `emit_bool_model` example's test of a 301-term flat `and` chain now
expects the parser's depth refusal (W0001, `recursion depth limit exceeded`)
rather than the node quota: under the example's `max_depth: 32` the chain is
about 300 levels deep, and depth is now measured. A new test,
`refuses_wide_shallow_trees_by_node_quota_before_checking`, keeps the node
quota covered with a balanced tree of 512 leaves that is only about 18 levels
deep. The macOS CI build caught this; the local loop had run the release test
binaries but not the example's own tests, which `BUILD` runs separately.
