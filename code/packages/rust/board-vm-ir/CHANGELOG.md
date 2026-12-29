# Changelog

## Unreleased — panic hook removed from the evidence harness (CI-S16)

- `tests/generated/warrant_evidence.rs` no longer installs the silent
  `std::panic::set_hook` from the shared evidence prelude (issue
  #21974). Both BUILD fronts now run the monkey-patch policy scoped
  to this package, and its CI-S16 allowlist entry is deleted.
  Verdicts and TAP output are unchanged.

## Unreleased

- Generated Warrant harnesses now fail with status 1 when a requested manifest cannot be written, after the complete TAP report is flushed.
- Use the shared CRC evidence controller's canonical temporary parent for the
  fresh IR manifest run, preserving Rust writer symlink checks and the exact
  committed-manifest comparison on macOS.
- Compute signed jump targets with checked index arithmetic relative to the
  next instruction pointer; preserve exact-end targets and reject underflow,
  out-of-bounds targets, and targets inside operands.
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
- Keep the IR BUILD fronts focused on IR evidence: the protocol-owned CRC
  fresh-output test is no longer part of the IR recipe or its direct input
  hash, while imported shared helpers remain hashed by both adopters.
