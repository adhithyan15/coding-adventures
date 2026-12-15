# VER04y slice 2 review fixes

- **Fail closed in the evaluator.** `Evaluator::new_hardware` / `eval` and
  `run_hardware_examples` refuse a document that holds a `machine` or `refines`
  declaration (W0815 / W0816 under `profile machine`, W0814 in another profile) with the new
  `CodegenErrorKind::MachineNotChecked`; before, such a document's examples ran and passed.
  `codegen::DiagnosticCode` gains `W0814`, `W0815`, `W0816`.
- **The realizes binding follows the family.** `validate_realizations` refuses any offered
  `profile machine` module with W0809 (lane `realizes-binding`) as it does a hardware one,
  named or not; the sentence names `machine`.
- The spec's 4.4 / 6.4 worked examples now use parenthesised continuation and parse as
  printed; the two fixtures are the spec's own text byte for byte and a test extracts them.
- New fixtures for the accepted side of the reservation (an example, a claim and a module
  named `machine`/`refines`, record fields so named) and two malformed rows.
- Tests that could not fail now can (node budget, identifier length, row caps, hardware
  parity compares parse codes too).
