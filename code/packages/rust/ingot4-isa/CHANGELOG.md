# Changelog

## Unreleased

### Documented

- README: pointer to `ingot4-isa-conformance`, the independent spec-derived vectors and properties
  (assurance slice A7 part 1, #22230) that back `gate.isa-model.matches-oracles` at rung `tested`,
  with the exact vote counts (183 vectors: model 183, simulator 125, gate-level 125, netlist 181; revised in the second fix round).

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
- `Defect`: 29 deliberately broken rules, for the test of the test (16 first, then 11 more
  and 2 undefined-byte decode defects); `Defect::visible_to_the_oracles` says which 4 only the
  netlist sweep can kill (undefined `0x7_` two bytes, `0xFB` as `TCS`, `0xE_` as `LDM`, `CMA`
  not gated by `halted`).
- Review fixes: `Step::clocks` (`max(consumed, 1)`, a halted machine ticks one clock, VER18
  12.4) and `Step::done_1`; `Isa::fetch_addresses` (clock 1 = `pc`, clock 2 = `pc + 1`, halted
  = `pc`); `TEST` is documented as read at the executing clock and active high (PF46 4.2
  note); `concrete::{step_one, step_outcomes, Outcome, fetch_addresses_scalar}`.
- Hostile callers: `lanes_of`, `values_of`, `unpack_states` return `Result` (more than 64 lanes,
  a width over 64 refused); `StepAig` fields are private (accessors) and `simulate` checks the
  input length; `bit_blast` clamps `max_ands` to `AND_CEILING` (2^22).
- Docs: the gap ids are *proposed* in VER18 section 9.2, not yet in the catalogue, and the scope
  of `matches-oracles` is stated; the `sp = 3` rule is described as `checked` against
  `stack_spec.rs` and restated here, not "proved".
- `required_capabilities.json` (empty), generated `src/capabilities.rs`, effect certificate,
  `BUILD` and `BUILD_windows` with the capability analyzer lines.

### Tests

- `tests/netlist_directed.rs`: all 256 first bytes (93 undefined) at `W = 8` and `W = 12`, from
  five reached states at three places (middle, `size - 2`, `size - 1`), `TEST` driven
  independently at each clock; state, clock count, fetch address per clock and `phase` are
  compared with the model; all 256 `rom_data` values on a halted machine; the whole `JCN` table.
  The four netlist-only defects each fail it.
- JCN edge pcs are actually visited (0xFFE added), one-byte instructions are lock-stepped at
  `0xFFF`, seeds are per-class, the gate-level `r` is decorrelated from the loaded value,
  the AIG cone of `consumed` is within `{halted, byte0}`, outputs ignore `byte1` unless the
  instruction is two bytes.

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
- Each of the 25 broken rules the oracles can see is caught by the footprint run and by
  `cpu_lockstep::mutation_sweep`; the other 4 are caught by the directed netlist sweep.

### Security

- `State::check` (and so `Isa::step`, `Isa::step_with` and `concrete::unpack_states`) now
  refuses a state whose register and stack lists have the wrong lengths with the new
  `IsaError::SlotCount`, through the new `State::check_slots`. Before, only the total of 24
  fields was checked, so a state with 17 registers and 2 slots (or 0 and 19) passed and then
  panicked in the step, and `unpack_states` zero-filled or truncated it. Found by the
  pre-push security review; the regression cases are in `tests/model.rs`.
