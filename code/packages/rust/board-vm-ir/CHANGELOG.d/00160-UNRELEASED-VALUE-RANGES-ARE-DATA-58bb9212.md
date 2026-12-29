## Unreleased — value ranges are data

- A range fault now names its operand (`Fault::operand`) and
  `FaultCause::admits(value, pin_count)` is its test. The predicates are
  `const fn`s the interpreter also calls: `gpio_mode_is_valid`,
  `read_length_fits`, `dns_response_length_fits`, `pin_exists`.
- The DNS rows state that a malformed hostname and a too-long query are
  reported in the order the encoder meets them.
- Test: a row with a handle kind has exactly one handle operand.
