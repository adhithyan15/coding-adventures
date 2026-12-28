# EDSAC gate-level raw-order decoder evidence

## Purpose and boundary

Add a direct, in-crate test of the real gate-level decoder helpers used by
`WorkingMachine::step_inner`. The test keeps the decoder private and does not
execute the 1,024-cell fetch network for every input. It makes no claim about
full-step state refinement, the functional decoder, or hardware.

## Exhaustive raw-order domain

Enumerate every 17-bit odd-cell order, `0..=0x1ffff`, exactly once. For each
raw value, drive the same production `wire_field`, `bit`, `decode_opcode`, and
`requires_short` helpers used by `step_inner`. Compare them to a literal
independent opcode table and the short-only set `{E, Y, I, O, F, Z, G}`.

Check the decoded ten-bit address against raw bits 1 through 10, the five-bit
opcode against bits 12 through 16, and operand length against bit 0. Keep bit
11 present in each raw value: it must not affect opcode, address, or legality.

The complete domain must partition into:

- 57,344 orders with one of 14 unknown opcode codes;
- 14,336 long-form orders for the seven short-only opcodes;
- 59,392 legal decodes.

Each of the 32 opcode codes appears 4,096 times. Each ten-bit address appears
128 times. The legal count includes 18 short forms and 11 long-capable codes,
with each independent field combination represented across bit 11.

## Shift-pulse scope

The production `pulse_count` helper scans the least-significant set bit across
the whole 17-bit order. Check it for every R/L raw order in the exhaustive
domain against an independent trailing-zero calculation. Add a paired bit-11
control showing that bit 11 changes the R/L pulse count when it becomes the
least-significant set bit. This is helper-level evidence only; R/L execution
and accumulator-state effects are not swept here.

## Negative controls and acceptance

- Toggling the long bit on a short-only E order changes it from legal to an
  invalid length.
- Toggling opcode bit 16 on that E order changes the opcode code to unknown.
- Exact domain and category counters must match the values above.
- The gate-level package BUILD test, Clippy, rustdoc, and Rust formatting checks
  must pass. The test remains separate from functional-package and step-level
  validation, which stay open under #23941.
