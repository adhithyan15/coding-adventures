# Changelog

## Unreleased

- Compute signed jump targets with checked index arithmetic relative to the
  next instruction pointer; preserve exact-end targets and reject underflow,
  out-of-bounds targets, and targets inside operands.
- Reject module code and constant-pool lengths that cannot be represented by the
  target `usize`; preserve the existing `LengthOutOfBounds` error and serialized
  parse-error precedence.
- Reject overflowing fifth-byte u32 ULEB encodings as `TruncatedUleb` before
  folding their out-of-range bits into the decoded length.
