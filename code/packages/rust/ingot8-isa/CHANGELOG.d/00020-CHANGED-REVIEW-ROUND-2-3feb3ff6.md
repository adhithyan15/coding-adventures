### Changed (review round 2)

- Mutation survivors closed (13): halted+fault stutter, halted stutter at depth, `Machine::run`
  bound, `Machine::load` at a start, `State::check` word 0, `from_parts` on a halted state,
  `RST`/`JMP` word 7, `MVI B`, immediate ALU and `SBB L` flag leaks under unreachable prior
  `z s p`, `MOV M,A` and `MOV L,M` at `M = 0x3FFF`.
- `tests/model.rs`: frame conditions derived from the table class on the 300 random pre-states;
  halted and halted+fault stutters; ALU forms looped over all 16 prior `CY z s p` patterns; no-flag
  test for `MOV`/`MVI`/`IN`/`OUT`; `RST`/`JMP` on a garbage stack; `State::check` at every index;
  `Machine::load`/`run` bounds; `Display` strings pinned.
- `tests/directed.rs`: `MOV`, `MVI`, `IN`, `OUT` value enumerations and every `M`-touching byte at
  the corners of the address space; the `light!` comparison also asserts no fault and
  `State::check`.
- `tests/oracles.rs`: the 63 undefined bytes and `HLT` run at all five PCs (`63 * 500`);
  header corrected (six mixes; PC left where the walk ended or forced to `0x3FFC..=0x3FFF`).
- `step()` doc: only running instructions mask the program counter.
- BUILD: the tarpaulin line runs `--lib --test model --test directed`; README runtime and wording
  corrected.

