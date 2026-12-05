# Changelog

## [Unreleased]

### Changed

- Migrate test suite off `pytest` / `pytest-cov` onto zero-dependency `coding-adventures-test-bootstrap` (TAP v14 `# tf-lane: python`, `--seed` support).

## [0.1.0] - 2026-04-16

### Added

- Initial implementation of `coding-adventures-beam-bytecode-disassembler`.
- Compact operand decoding for an initial BEAM instruction subset.
- Symbolic instruction and operand models for downstream tools.
- Label indexing and export lookup helpers for decoded modules.
- Unit tests covering instruction decoding and function discovery.
