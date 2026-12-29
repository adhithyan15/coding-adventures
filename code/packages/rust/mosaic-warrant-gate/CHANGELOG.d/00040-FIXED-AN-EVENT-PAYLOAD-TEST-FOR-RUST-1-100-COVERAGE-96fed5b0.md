### Fixed — an event payload test for Rust 1.100 coverage

- `tests/errors.rs` gains `an_event_payload_a_contract_cannot_express`: an
  `emit` whose payload is `color` is valid `.mil` but has no contract type
  yet, and the gate refuses it with `MOS-C104`. No test reached that refusal.
- Why now: CI moved to Rust 1.100, whose coverage attributes lines differently,
  and the crate's coverage fell to 94.95% against its 95% floor with no code
  change. The new test covers a real refusal path, not a line-count trick, and
  lifts coverage to 95.36% on 1.100 (and above 96% on 1.97). The floor stays
  at 95%.
