# Changelog

## 0.1.0

First chip client of the hardware-proof engine (VER18; #20800, #20801; epic #20816).

- Specifications written from PF46 and independent of the netlist builders: the ALU (every op,
  carry and borrow), the instruction decoder (all 256 opcodes in both phases, every control
  line) and the JCN condition, each in two forms (`BvDomain` for the SAT miter and the 64-lane
  enumeration, and a plain-integer native form), so the receipt can say `domain: full`.
- Claims `gate/ingot4/alu`, `gate/ingot4/decoder`, `gate/ingot4/jcn-condition`; `gen` writes
  `receipts/blocks.txt`, `check` regenerates it and compares byte for byte (wired into BUILD).
- The receipt has, per block, a `/miter` row (UNSAT, DRAT accepted, rung `checked`, sabotage
  control SAT and replayed, per-output controls all killed) and an `/exhaustive` row
  (`domain: full`, 8192, 512 and 128 cases).
- Tests: committed receipt current, tampered and hostile receipts (`HW09`), every one-gate
  sabotage of each block caught with an independently replayed counterexample, wrong
  specifications caught by SAT and enumeration alike, the ALU native form against
  `intel4004-gatelevel`, forbidden-word scans.
- Found while writing the ALU specification: the incoming borrow of SUB is `CY` itself (the
  carry-in is `~CY`); a first reading as `~CY` was refused by the engine with a counterexample
  at once, as it should be.
