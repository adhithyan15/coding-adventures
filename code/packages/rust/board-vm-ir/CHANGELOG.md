# Changelog

## Unreleased

- Generated Warrant harnesses now fail with status 1 when a requested manifest cannot be written, after the complete TAP report is flushed.

- Reject module code and constant-pool lengths that cannot be represented by the
  target `usize`; preserve the existing `LengthOutOfBounds` error and serialized
  parse-error precedence.
- Reject overflowing fifth-byte u32 ULEB encodings as `TruncatedUleb` before
  folding their out-of-range bits into the decoded length.
- Add source-bound Warrant evidence for the public `called_capability` export:
  all 256 `CallU8` and 65,536 `CallU16` operands, plus 17 named bounded
  `None` examples for the other `Op` constructors. Fresh-manifest checks and
  isolated narrowing/`Halt` mutants check that generated evidence observes the
  real export.
- Run the bounded IR source-mutation acceptance checker from both platform
  BUILD fronts, not just its helper tests.
