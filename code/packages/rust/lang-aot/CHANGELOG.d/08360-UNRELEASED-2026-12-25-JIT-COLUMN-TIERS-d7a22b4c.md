## Unreleased - 2026-12-25 (lang_matrix: the JIT column says which tier ran, #22950)

* `lang_matrix.rs`: each Jit cell now reads `JITCore::report()` and is labelled
  `compiled`, `partial-jit` or `interpreted`. The sweep prints every cell that
  fell back and a count per language; only `compiled` cells count as passes of
  the JIT (#21482). Falling back does not fail a cell.
* With `jit-core` running a compiled entry (#22950), 311 of 1112 Jit cells run
  some compiled code and 87 run only compiled code (before: 224 and 0).
  Twig, COBOL, Perl, Brainfuck and FLOW-MATIC cells are still all interpreted.
* New test `the_jit_column_labels_the_tier_that_actually_ran`, added to
  `BUILD` and to the reviewed selector inventory.
