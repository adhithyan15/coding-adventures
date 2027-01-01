## Unreleased — Sim tests expect the budget check where the board makes it

- The runtime now checks an instruction budget where a program can go
  backwards or a waiting call returns (BVM03, "Instruction Budget"). The
  budget test expects 104 instructions, and the background tests put a
  one-lap loop first so that the result still comes through `poll`.
