# Changelog: `ingot4-oracles`

## 0.1.0 (2026-12-08)

Plan item 8 of Ingot-4, acceptance for issue #20807: the netlist joins the lock-step.

### Security review (before first push)

Passed with LOW/INFO findings; fixed:

- LOW (CWE-190/789): `NetlistOracle::from_netlist` took the PC width from
  a caller-supplied netlist's `rom_addr` port unchecked; the oracle shifts
  by it and sizes its halt-freeze probe ROM at 2^W bytes.  It now refuses
  any width outside `1..=MAX_PC_WIDTH` (16) before building a simulator.
- `PcWrapped` was also recorded for a JUN, JMS or BBL in the last bytes
  whose target happened to equal the wrapped address.  Only instructions
  that fall through (or may: JCN, ISZ) are flagged now.
- BUILD and BUILD_windows run the doctests.
- Not changed: `examples/mutation_report.rs` is a developer tool (unbounded
  `--extra`, unvalidated report name); the `cy` pin and the TEST pin stay
  uncovered (issue #21054).

### Added

- `NetlistOracle` (`src/netlist_oracle.rs`): the Ingot-4 top level (`ingot4_netlist::TopCpu`) as a
  `cpu_lockstep::Oracle` at any PC width (8 and 12 are the profiles).  One `step` is one instruction
  boundary (1 or 2 clocks, until the `phase` flop is 0); the trace mnemonic comes from an independent
  21-opcode table (`src/opcodes.rs`), the stack is renumbered `kit[(k+1)%3]` to `oracle[k]`.
- PF46d section 10.2 is reported, never faked: an out-of-subset opcode makes `step` return `Err`
  (`Undefined::OutOfSubset`), a PC that wraps at 2^W and a `JUN`/`JMS` target wider than the PC are
  recorded (`Undefined::PcWrapped`, `Undefined::JumpTruncated`) and show up as a divergence against the
  4004 oracles.  `undefined()` lists them (at most 16 per load).
- Pin and halt checks inside `step`: `halted` and `phase` pins equal their flops, `dbg` shows `ACC`,
  at the halt all 16 registers are peeked through `dbg`, and the halted machine is clocked with seven
  writer opcodes on `rom_data` and must not change (PF46d section 5).
- `GateMutable` for the netlist (`src/mutants.rs`): a deterministic plan of single-cell faults on the
  flattened netlist (dual and inverted gate kinds, output stuck-at-0/1, swapped `MUX2` data inputs,
  dropped flop reset).  A fault is applied to one instance only while a simulator is built, then
  reverted, so the shared netlist is never damaged.  Every simulator is warmed up (a scrambling
  program, reset, a half-fetched instruction, reset) so a cut reset is observable.
- `stimulus` (`src/stimulus.rs`): seeded random valid programs (always halting except every fourth seed,
  which pops an empty stack on purpose), placed at a random offset in a chosen 256-byte page.
- Tests: three-way corpus and 60 random programs at both widths, the 4-deep call wrap, the stack
  renumbering, each PF46d 10.2 case, hostile ROMs (every single-byte ROM, garbage ROMs, degenerate
  loops, size violations), a mutation caught at the first affected instruction (checked against an
  independent side-by-side stepping), a bounded sample sweep, the full G1 and whole-corpus sweeps
  (`--include-ignored`, release), the page-crossing carry mutants.
- `examples/mutation_report.rs`: the per-program and union kill rates and the survivor list.
