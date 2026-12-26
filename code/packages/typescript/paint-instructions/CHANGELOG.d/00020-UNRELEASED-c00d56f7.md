## Unreleased

### Changed

- Migrated test runner from Vitest (`vitest`, `@vitest/coverage-v8`) to
  `@coding-adventures/test-bootstrap` and Node's native test runner
  (`node --test --experimental-transform-types` with
  `--experimental-test-coverage --test-coverage-lines=90`).
- Added `BUILD_windows` aligned with `BUILD`.

### Added

- Optional `PaintClip.path` commands for exact clipping while retaining
  conservative rectangular bounds.
- `PaintText` instruction — string-level text rendering for runtimes that own shaping at paint time (HTML Canvas 2D, and future SVG / CSS targets). Carries `{text, font_ref, font_size, x, y, fill}`; the `font_ref` scheme prefix (`canvas:`) routes dispatch. Companion to `PaintGlyphRun` (which stays the instruction for glyph-ID-addressable backends like Metal / Direct2D). See spec TXT03d and the revised P2D00 "GlyphRun vs Text" section.
- `paintText(x, y, text, font_ref, font_size, fill, options?)` factory helper.
- `PaintText.text_align?: "start" | "center" | "end"` — horizontal alignment of text relative to `x`. Default `"start"`. Canvas backends map this directly to `ctx.textAlign`. Needed to support use cases (e.g. table cells) that previously lived in `draw-instructions.DrawText.align` and are now migrating to PaintText.

### Fixed

- import the `PixelContainer` type locally as well as re-exporting it so sibling TypeScript packages can type-check against `paintImage()` and `PaintImage.src`

