## [Unreleased] - UI97 parity corpus

### Added

- `tests/ui97_parity.rs` holds the crate to what the TypeScript Code 39
  Visualizer showed: scenes in modules, normalized values, statistics, the
  character table and the refused characters (UI97 brick 26). The corpus and
  its one-off generator are in `code/specs/data/ui97-parity/`.

### Documented divergence

- The old page draws a value of any length; `layout_code39` refuses more than
  4096 characters. The owner approved keeping the limit (2026-12-29): real
  scanners read a few dozen characters, and it bounds the scene built from
  untrusted input. The corpus marks the case and a test holds both sides.
