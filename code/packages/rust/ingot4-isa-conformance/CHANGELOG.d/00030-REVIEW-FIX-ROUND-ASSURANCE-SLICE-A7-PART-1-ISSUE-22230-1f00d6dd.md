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
  without the mask.  (Superseded by the second fix round: the five vacuous agreements are now `unobservable` exclusions.)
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

