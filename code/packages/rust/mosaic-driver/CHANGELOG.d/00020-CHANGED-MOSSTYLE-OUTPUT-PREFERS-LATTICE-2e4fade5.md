### Changed - mosstyle output prefers Lattice

- `mosaic --style <path.msl>` now prints `CompileOutput.lattice` instead of
  a CSS artifact.
- Full pipeline JSON summaries now include `lattice` and `style_map_json`;
  CSS is a downstream Lattice-transpiler concern for web targets.

## [0.1.0] - 2026-05-11

