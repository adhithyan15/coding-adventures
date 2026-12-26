## [Unreleased] - named the energy form-family test case type

- `tests/facts_energyformfamily_e2e.rs` declares its case table with a named `FormCase` type alias,
  so `cargo clippy --all-targets -- -D warnings` no longer rejects it (`clippy::type_complexity`).
  No library or CLI code changed.
- The energy-forms, energy-conversion-example and precipitation-types tests assert their single
  expected row directly instead of looping over a one-element array (`clippy::single_element_loop`).
