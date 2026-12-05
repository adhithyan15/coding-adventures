# Changelog — @coding-adventures/image-codec-ppm

## Unreleased

### Changed

- Migrated test runner from Vitest (`vitest`, `@vitest/coverage-v8`) to
  `@coding-adventures/test-bootstrap` and Node's native test runner
  (`node --test --experimental-transform-types` with
  `--experimental-test-coverage --test-coverage-lines=90`).

## 0.1.0 — 2026-04-05

Initial release.

- `PpmCodec` class implementing `ImageCodec`
- `encodePpm(pixels)` — PPM P6 bytes; alpha dropped (PPM has no alpha channel)
- `decodePpm(bytes)` — decoded pixels have A=255; handles '#' comment lines
- 13 tests, all passing
