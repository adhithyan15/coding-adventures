## [Unreleased] - Tests move to test-bootstrap

### Changed (test runner)

- Tests run on Node's own runner through `@coding-adventures/test-bootstrap` (spec B06b); `vitest`, `@vitest/coverage-v8` and `jsdom` are gone.
- The coverage gate rises from 90% lines to 95% lines, branches and functions, and `BUILD` fails if a `src/` file is missing from the report.
- `semver` is no longer in the lockfile: it came in only through `@vitest/coverage-v8`.

### Added

- `createCanvasVM(host?)`: `Path2D`, `ImageData` and `OffscreenCanvas` come from a `CanvasHost`, by default `globalThis`, so existing callers are unchanged. This is a narrow bridge for the canvas gap B06b records; it is not a canvas port.

### Changed (behaviour)

- Where `Path2D` or `ImageData` is missing, the `ReferenceError` now reads `PaintVM Canvas: <name> is not available`.
