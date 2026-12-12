# Changelog

## 0.1.0

Security review at push: the `wrote <path>` and `<path> is current` success lines escape the
receipt path through the same `show()` as every error line (a newline, ESC or bidi override in
`--receipt` reached stdout raw); a test pins it and fails without the fix. The capability file now
says that only `..` is refused and absolute paths are the caller's choice.

Review round 1: the sabotage sweep is the whole catalogue (514/372/24, all caught, asserted
equal to the total); each block's module is the netlist top (`module ingot4_alu`, no wrapper);
`tests/pf46_semantics.rs` re-derives every decoder line from instruction semantics; the
decoder specification now cites its real sources; the command line takes `args_os` and maps a
failed write to standard output to exit 2; the receipt reader re-checks the opened handle and
names the path in errors; temporary names are tried in turn instead of failing on a stale one;
tests use fresh scratch directories only and the word scan covers BUILD_windows, the
capability file and the tests.

First chip client of the hardware-proof engine (VER18; #20800, #20801; epic #20816).

- Specifications written from PF46 (the decoder's control-line names and `alu_op` assignments
  from PF46d section 4 and the header of `ingot4-netlist/src/decoder.rs`) and independent of the
  builders' gate networks: the ALU (every op,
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
