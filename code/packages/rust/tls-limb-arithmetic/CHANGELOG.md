# Changelog

## Unreleased

- Add checked single-limb wide multiplication and multiply-accumulate for
  widths 4, 8, 32, and 64, preserving the existing add/sub error API.
- Replay the pinned F03e2 multiply corpus through the public operations and
  check targeted output mutations against fixed expectations. No timing or
  field-arithmetic claim is made.

## 0.1.0

- Add checked fixed-width unsigned limb add-with-carry and subtract-with-borrow
  at 4, 8, 32, and 64 bits with typed bit inputs and outputs.
- Replay the F03b pinned independent oracle receipts through the public Rust
  API; this does not claim constant-time behavior or a generated proof.
- Scope Linux Tarpaulin coverage to this package's library and tests with the
  LLVM engine; retain the 90% source coverage floor.
- Check finite widened-versus-serial add/borrow bit-vector miters at widths
  4/8/32/64 with pinned DRAT receipts and validated SAT mutation witnesses;
  this is model-only evidence, not a source proof.
