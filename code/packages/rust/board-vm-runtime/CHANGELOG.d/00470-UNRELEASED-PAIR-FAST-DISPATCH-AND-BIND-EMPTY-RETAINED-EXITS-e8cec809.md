## Unreleased: pair fast dispatch and bind empty retained exits

- Pool small effect operands and dispatch adjacent counted words without
  changing the original instruction charges, pause points or fault offsets.
- Bind a zero-depth retained exit to its independently checked immutable
  module and image. Other exits retain the original replay.
- Name the canonical dispatch form separately for timing calibration. Test
  consecutive entries and exact pin and bus release on the actual fast path.
