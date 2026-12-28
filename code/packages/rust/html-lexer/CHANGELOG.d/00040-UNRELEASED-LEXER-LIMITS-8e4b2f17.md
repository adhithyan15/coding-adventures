## Unreleased lexer limits

### Changed

- The lexer now has the tokenizer's default limits (64 MiB of input, 4096
  stored diagnostics); `TokenizerLimits` is re-exported to change them.

### Added

- A heap-bound test of the shipped HTML machine on its worst shapes.

