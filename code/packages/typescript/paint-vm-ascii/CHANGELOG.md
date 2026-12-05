# Changelog

## Unreleased

### Changed

- Migrated test runner from Vitest (`vitest`, `@vitest/coverage-v8`) to
  `@coding-adventures/test-bootstrap` and Node's native test runner
  (`node --test --experimental-transform-types` with
  `--experimental-test-coverage --test-coverage-lines=80`).
- Added `BUILD_windows` aligned with `BUILD`.

## 0.1.0

- add the initial PaintVM ASCII backend
- render rects, lines, glyph runs, groups, clips, and plain layers to text
- add tests for clipping, intersections, and PaintVM integration
