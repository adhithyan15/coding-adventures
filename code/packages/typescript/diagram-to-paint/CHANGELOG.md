# Changelog

All notable changes to this project will be documented in this file.

## Unreleased

- Migrate test runner from `vitest`/`@vitest/coverage-v8` to `@coding-adventures/test-bootstrap` and `node --test --experimental-test-coverage`.

## [0.1.0] - 2026-04-23

### Added

- PaintScene lowering for layouted graph diagrams
- Shape lowering for rounded rectangles, ellipses, and diamonds
- Polyline edge lowering with arrowheads
- Text labels via `PaintText`
- End-to-end DOT pipeline smoke test
