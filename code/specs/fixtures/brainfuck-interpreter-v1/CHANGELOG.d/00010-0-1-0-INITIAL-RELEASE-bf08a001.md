## 0.1.0

- Initial neutral conformance corpus `brainfuck-interpreter-v1` (56 literal
  vectors: all 52 BF08 gold cases covering tape wrapping, off-tape movement vs
  cell-touch `Trap.Bounds`, partial `stdout` preservation, raw byte I/O and EOF,
  loop nesting limit 83/84, and exact `(line, column)` bracket refusals, plus
  4 explicit step/output budget and invalid-budget vectors).
