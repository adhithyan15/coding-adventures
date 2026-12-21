# Changelog

## [0.1.0] - 2026-12-17

### Added

- Slice G1 of VER04z: an independent Go reader for Warrant source.
- `Admit` implements VER04a source admission:
  - bounded size, scan work and buffer charge;
  - refuses invalid UTF-8, with the range of the whole broken sequence, a leading BOM, NUL, and a lone CR;
  - folds CRLF to LF;
  - maps any normalized position back to the original byte, line and column.
- `CaptureLayout` implements VER04b significant layout:
  - synthetic INDENT, DEDENT and NEWLINE at zero-width positions;
  - words, symbols, numbers with width suffixes, hex literals, bytes literals and text literals;
  - indentation ignored inside brackets;
  - refuses tabs in indentation and inconsistent dedents;
  - bounded tokens, depth and work.
- Tests:
  - a differential conformance test against `rust/warrant-grammar` on the shared `warrant-layout-v1` fixtures (120 inputs, every field compared);
  - unit tests for every limit boundary;
  - a UTF-8 test that compares against Go's own decoder;
  - a fuzz test of the reader's invariants.
