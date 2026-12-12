# Changelog

## [Unreleased]

### Changed

- Migrated the test suite off JUnit 5 and `kotlin.test` onto `kotlin/test-bootstrap` (TF01g Level 0 runner + TAP v14 output).

## 0.1.0 — Initial release

- `PixelContainer(width, height, data)` — RGBA8 row-major pixel buffer.
- `PixelOps` singleton with `pixelAt`, `setPixel`, `fillPixels`.
- `ImageCodec` interface defining `mimeType`, `encode`, `decode`.
- Test suite covering default/explicit buffers, OOB policy, row-major
  offsets, channel interleave order, `fillPixels`, and the `ImageCodec`
  contract shape.
