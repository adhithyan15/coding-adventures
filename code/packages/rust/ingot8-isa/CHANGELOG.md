# Changelog

## Unreleased

### Added

- New crate (Ingot-8 slice **I8-04a**, `code/specs/ING07-ingot-8.md` section 9.1, issue #21800):
  the executable ISA model, model part only.
  - `state`: `State` (7 registers, 4 flags, 8 x 14-bit push-down stack with word 0 = PC, 3-bit
    depth, `halted`, `fault`), `Flags`, the invariant check `State::check`, the typed
    `StateError`, and the F12 push and pop (shift regardless of depth, word 7 zero-filled on a pop).
  - `opcodes`: the 256-row isa-table as typed values (`table`, `info`, `Class`, `OpInfo`), built from
    the committed `isa-table.tsv` through `ingot8-isa-table-check`; never hand-copied.
  - `step`: `decode` (the model's own `match` on the opcode fields) and `step` (state, `Ext`) to
    (state, `Fx`); total, no panic path. The 63 undefined bytes fault atomically; a halted state is
    a stutter; jump targets use `b2[5:0]`; `OUT 25` and `OUT 29` write nothing (F4).
  - `concrete`: `Machine` (16 KiB memory, 8 input and 24 output latches around the model),
    `step_lanes` (up to 64 independent cases per call; a loop over the scalar step), typed
    `MachineError`.
- `tests/oracles.rs`: the model against `intel8008-simulator` and `intel8008-gatelevel` on all 256
  first bytes from randomised reachable states (random images, forced registers and stack depth,
  forced PC including `0x3FFC..=0x3FFF`): full state, memory and latches; the 63 undefined bytes and
  the F13 crossing case are tagged and counted; directed tests for F4, F7, F8, F9, F11, F12, F13,
  halt and fault.
- `tests/model.rs`: decoder against the isa-table on all 256 bytes; ALU, `INR`/`DCR`, rotates,
  conditions exhaustive against an independent reference; one hand-computed example per class;
  state, machine and error API.
- BUILD, BUILD_windows, `required_capabilities.json` (no capabilities), `effect_certificate.json`.

### Changed (review round 1)

- `Fx::clocks` returns `u16` (it computed `3 * cycles` in `u8` and panicked in debug for
  `cycles >= 86`); test over every `cycles` value.
- `opcodes::OpInfo` now carries the table's `dst`, `src`, `cond`, `sense`, `port` and `bus` columns.
- `tests/directed.rs` (new): enumerated differentials: ALU (8 ops x every `A` x every operand x `CY` x
  9 source forms vs the simulator; boundary values vs the gate-level model), `INR`/`DCR` of every
  destination, rotates vs both oracles.
- `tests/oracles.rs`: control flow (42 bytes + 63 undefined) x 10 flag combinations x depths 0..=9 x
  5 program counters incl. the page end; a depth x flags grid (80 states x 256 bytes); `IN`/`OUT`
  every port byte x flags x latch/pin/`A` values; the campaigns now prepare flags with ALU code and
  run 12 walks per image (56 to 67 distinct contexts each, reported, not hidden); the gate-level
  model runs every state of every campaign and equality of `defined_gate` and `defined_sim` is
  asserted in all four.
- Ordinary lock-step cases now assert `!fault`, the state invariants and the effect record equal to
  `common::expected_fx` (derived from the isa-table row and the pre-state), and `fx` against the
  oracle trace; `wrap_check` also runs `Machine::ext` + `step` at the page end.
- Coverage guards that did not guard are replaced: conditional bytes are counted taken and not
  taken per depth; `garbage_beyond_depth == 0` is asserted.
- `tests/model.rs`: rotates against a genuinely independent bit-by-bit reference; conditions over
  all depths 0..=7 (they were checked at depth 1 only); `INR`/`DCR` of every destination; all eight
  ALU source forms exhaustive; the canonical effect record of every byte.
- Wording: "exhaustive" only where it is, the contexts count stated, the verb "proves" removed.

### Changed (review round 3)

- `step()` now masks the program counter on **every** running path (option (a) of the review): a
  taken `RET`/`Rcc` that pops a wide word 1 leaves `pc <= 0x3FFF`. Reachable states are unchanged
  (their words are 14-bit). Other stack words pass through unchanged; halted and undefined steps
  return the state as it was. Pinned by `step_never_panics_on_illegal_states`.
- `tests/model.rs`: halted and halted+fault stutters over all 256 bytes (random states and a
  depth x fault grid); `step_lanes` over 64 distinct lanes (halted and faulting among them)
  against `step`; `from_parts` returns what it was given; `State::check` error precedence;
  `Machine::run` counts a faulting step; every `OpInfo` column against the table; F10 test.
- `tests/directed.rs`: the program now lives at `0x1000` behind a `JMP`, so all six memory values are
  really placed at `M = 0x0000`.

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

### Deviations from `ISA-ingot8-step-model.md` (the contract is amended in the same commit)

- The contract says `step` is written once over `hw_proof::BvDomain` and `State<V>` is generic.
  I8-04a is the model part only and `step` is a scalar `match`, as ING07 section 9.1 says ("own
  `match`"); the `BvDomain` form is I8-04b.
- `concrete` offers a many-cases-per-call loop, not bit-slicing (see above).
