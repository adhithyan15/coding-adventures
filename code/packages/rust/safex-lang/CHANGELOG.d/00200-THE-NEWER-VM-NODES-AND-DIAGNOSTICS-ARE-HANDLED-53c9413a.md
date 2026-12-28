## The newer VM nodes and diagnostics are handled

- Integration with `safex-vm` M2c and M3: its `the same text as` diagnostics map
  to this crate's codes, `SFX-IR-005` to `SFX-INT-001`, and the separated-list
  check fails closed on `SameText` and `Nested` nodes, which this front end
  does not produce.
