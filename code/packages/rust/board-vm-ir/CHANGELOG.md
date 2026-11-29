# Changelog

## Unreleased

- Reject module code and constant-pool lengths that cannot be represented by the
  target `usize`; preserve the existing `LengthOutOfBounds` error and serialized
  parse-error precedence.
