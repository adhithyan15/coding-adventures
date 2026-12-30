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

