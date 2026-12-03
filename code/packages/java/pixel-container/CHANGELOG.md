# Changelog

## [Unreleased]

- Migrated unit tests from JUnit 5 to `java/test-bootstrap` (`com.codingadventures:test-bootstrap:0.5.0`) emitting TAP v14 via `L0Runner`, removing external test dependencies for offline builds.

## 0.1.0

- Add initial Java `pixel-container` package (IC00)
- Provide `PixelContainer` RGBA8 buffer with row-major top-left layout
- Provide `PixelOps` static helpers: `create`, `pixelAt`, `setPixel`, `fillPixels`
- Provide `ImageCodec` interface for pluggable image encoders/decoders
