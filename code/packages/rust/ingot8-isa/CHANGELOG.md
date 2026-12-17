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

### Deviations from `ISA-ingot8-step-model.md` (the contract is amended in the same commit)

- The contract says `step` is written once over `hw_proof::BvDomain` and `State<V>` is generic.
  I8-04a is the model part only and `step` is a scalar `match`, as ING07 section 9.1 says ("own
  `match`"); the `BvDomain` form is I8-04b.
- `concrete` offers a many-cases-per-call loop, not bit-slicing (see above).
