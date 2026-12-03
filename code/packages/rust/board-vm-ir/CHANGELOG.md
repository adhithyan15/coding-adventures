# Changelog

## Unreleased

- Reject module code and constant-pool lengths that cannot be represented by the
  target `usize`; preserve the existing `LengthOutOfBounds` error and serialized
  parse-error precedence.
- Reject overflowing fifth-byte u32 ULEB encodings as `TruncatedUleb` before
  folding their out-of-range bits into the decoded length.
