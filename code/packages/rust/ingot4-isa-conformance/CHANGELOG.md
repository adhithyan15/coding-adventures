# Changelog

## Unreleased

### Review-fix round (assurance slice A7 part 1, issue #22230)

- **Netlist machine on `TopCpu`.**  `NetMachine` drives `ingot4_netlist::TopCpu` directly: a driver
  program of `JUN`+`JMS` pairs loads any stack state, `FIM`/`LDM`/`IAC` set registers, carry and
  accumulator, `JUN pc` (or `JUN pc-1` then `HLT`) positions it, `set_test` drives `TEST`, and the
  instruction under test is stepped.  Votes per machine on the 183 vectors, before and after
  (before = 177 vectors): model 177 -> 183, `intel4004-simulator` 126 -> 131,
  `intel4004-gatelevel` 126 -> 130, netlist 116 -> 181.  The netlist is now excluded only from the
  two `sp = 3` vectors (the 2-bit pointer value 3 is unreachable from reset, PF46 6.4).
- **Honest exclusions.**  Every excluded machine is run on the vector (the 4004 oracles
  *unmasked*) and must refuse or disagree for the reason `why` gives (TEST, halted, `sp=3`,
  rejects an undefined opcode, implements an undefined opcode); a machine that reproduces the vector
  fails the test and must be listed.  The six W = 8 vectors (`JCN.w8-not-taken-wraps`,
  `JUN.w8-*`, `JMS.w8-pushes-w-bit-address`, `JMS.w8-return-address-wraps*`) that the 4004 oracles
  passed only through `mask_to_width` (their raw 12-bit PC differs) now exclude them as `masked`
  (the three `WRAP.*` 8-bit vectors, already excluded, say `masked` too); a 4004 oracle listed on a W = 8 vector must agree
  without the mask.  Oracles are also listed where they do agree (`SRC`, `DCL`, `WRM`, `WPM`,
  `RDM` on the behavioural oracle).
- **Coverage rule fixed.**  The opcode-coverage test counted `HALTED.*` vectors as hits; it now
  needs an *executing* vector per opcode, voted on by a non-model machine, and a test proves the
  rule fails for an opcode with only halted (or only model-only) vectors.
- **Halted clocks.**  All `HALTED.*` vectors state `clocks 1` and cite the step-model section 3;
  `a_halted_machine_ignores_every_byte` asserts it on the model and the netlist.  New properties
  for `Step::done_1` and `Isa::fetch_addresses` (model, and the netlist's `rom_addr` pins).
- **More vectors.**  `JCN` zero test with `acc = 8` and `acc = 4` (both polarities), `IAC` with
  `acc = 9`, undefined byte `0x09`.
- **Properties are mutation-checked.**  The property rig can break one `ingot4_isa::Defect`; all
  29 are killed by some property (and by the vectors).
- **Citations and wording.**  `UNDEF.RAM-and-io-row-E` (WRM) cites tier C, `UNDEF.RDM` cites PF46d
  11 D7 and the step-model "Undefined opcode" rule, `HALTED.*` cite step-model section 3.
- **Hardening.**  Every public function taking a PC width rejects anything but 8 or 12;
  `spec_table` no longer slices the spec line unchecked (a short or multi-byte line is a typed
  error); the vector parser rejects repeated keys and a machine listed twice in `oracles`;
  `Rig::all` fails on an unexpected oracle refusal instead of dropping it.
- **Spec.**  PF46 6.4 now says "a pop reads slot 1 in section 5 numbering" for the unreachable
  pointer value 3, closing the open question below (the vector `STACK.sp3-pop` cites it and the
  property asserts the slot).

### Added

- Assurance slice A7 part 1 (issue #22230, epic #22223): independent validation of the Ingot-4
  ISA model for the claim `gate.isa-model.matches-oracles`.  Rung of evidence: **tested**.
- Hand-written conformance vectors from the PF46 instruction table, in
  `code/specs/data/ingot4/isa-vectors/*.txt` (each cites its spec section), with a parser and a
  runner that execute each vector on the `ingot4-isa` model, `intel4004-simulator`,
  `intel4004-gatelevel` and the Ingot-4 netlist (state injected directly, or built by a short
  ROM prologue for the netlist) and report every disagreement with the expected state.
- Spec-derived property tests (`tests/spec_properties.rs`): exhaustive sweeps of the rules PF46 and
  PF46d state, with expected values computed in the test from the spec's formulas, not from the
  model.
- `spec_table`: parses the 21-opcode list out of PF46 4.2 and 4.3 so that "every opcode has a
  vector" is computed from the spec, not from the model's decoder.
- The test of the test: the vectors, and separately the properties, fail for every one of the 29
  `ingot4_isa::Defect`s.

### Findings

- No disagreement: every vector and property holds on the model, both 4004 oracles (inside their
  domain) and the netlist.
- Closed spec question: PF46 6.4 did not say which slot a pop reads when the pointer is 3
  (unreachable from reset); `ISA-ingot4-step-model.md` 3.1 says slot 1.  PF46 6.4 now says so too
  and the model, `STACK.sp3-pop` and a property agree.
