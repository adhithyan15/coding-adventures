# Changelog

## Unreleased

### Added

- First slice of issue #20805 (Ingot epic #20816): the Ingot-4 ISA step model.
  `Isa::step(state, byte0, byte1, test) -> (state', consumed)`, written once over
  `hw_proof::BvDomain`, so the same text is executable (`Concrete`, 64 lanes per call) and
  bit-blastable (`Symbolic`). Specified first, in `code/specs/ISA-ingot4-step-model.md`
  (and PF46 section 5.1).
- Runtime PC width `8..=12` (8 = Tiny Tapeout, 12 = architectural); typed refusals for a bad
  width, a wrongly shaped state or input, and a faulted domain; no panic on caller input.
- The 21 defined opcodes of PF46 sections 4.2 and 4.3; every other first byte is a one-byte
  `NOP` (as built); a halted machine holds and consumes 0 bytes; the PC wraps at 2^W;
  `JUN`/`JMS` targets are cut to `W` bits; `JCN` reads the live `TEST` pin and takes the page
  of the next instruction; the stack is the 4004 oracles' (next-write) numbering, with
  `sp = 3` defined as built.
- `opcodes`: an independent opcode table (length, mnemonic) for the 256 first bytes.
- `concrete`: scalar `ArchState` <-> bit-sliced conversion; `step_cases` runs any number of
  cases 64 at a time.
- `symbolic`: `bit_blast(w, max_ands, defect)` builds the AIG of one step (1289 AND nodes at
  `W = 8`, 1445 at `W = 12`) and simulates it on 64 patterns at once.
- `IsaOracle`: the model as a `cpu_lockstep::Oracle` and `GateMutable`.
- `Defect`: sixteen deliberately broken rules, for the test of the test.
- `required_capabilities.json` (empty), generated `src/capabilities.rs`, effect certificate,
  `BUILD` and `BUILD_windows` with the capability analyzer lines.

### Tests

- Footprint-exhaustive lock-step against `intel4004-simulator` (both widths) and
  `intel4004-gatelevel` (`W = 12`), per opcode class; 10 000 random full states per class
  against the simulator, 150 (`W = 12`) and 75 (`W = 8`) against the gate-level oracle.
- The golden corpus G1-G7, G5e, U1: the model alone reaches the recorded final states, and
  all three machines agree step by step through `run_lockstep` at both widths; seeded random
  programs agree three ways.
- The "as built" rules against the netlist (`TopCpu`): `TEST = 1`, undefined opcodes, `HLT`
  then more bytes, PC wrap, target truncation, at `W = 8, 10, 12`.
- Concrete and symbolic forms agree on random, footprint and awkward states, with and without
  each broken rule.
- Every one of the sixteen broken rules is caught by the footprint run and by
  `cpu_lockstep::mutation_sweep`.
