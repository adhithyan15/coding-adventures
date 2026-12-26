## Unreleased input and diagnostic limits

### Added

- `TokenizerLimits { max_input_bytes, max_diagnostics }`,
  `Tokenizer::with_limits` and `limits`, `diagnostics_dropped` and
  `diagnostic_count`.
- `TokenizerError::LimitExceeded`.

### Changed

- **Behaviour change (CWE-400, CWE-770).** `push` now accepts 64 MiB between
  resets, and 4096 diagnostics are kept. Diagnostics were the largest heap
  amplifier, at 142 to 287 bytes per input byte.

### Fixed

- A work meter that panicked while the duplicate-attribute index was being
  emptied could leave the old names in it.

