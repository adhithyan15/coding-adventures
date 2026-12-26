## Unreleased

- **Security:** `jsdom` `^31.1.0` (was `^25.0.0`) so the test tree resolves
  `parse5` 8.1.1 or later, clearing GHSA-wp8c-jm64-5g84 (high: denial of
  service). Test dependency only. jsdom 31 needs Node `^22.22.2`,
  `^24.15.0` or `>=26`; CI uses 22.23.5.

### Fixed

- `vitest.config.ts` now sets `testTimeout` and `hookTimeout` to 30 s. On
  main's sharded full build a stalled worker failed trivial synchronous tests
  after 5-18 s of wall clock; vitest's 5 s default assumed an idle machine.

### Changed

- `CanvasTable` now renders through `@coding-adventures/paint-vm-canvas` instead of `@coding-adventures/draw-instructions-canvas`. The table builds a `PaintScene` (paint-instructions IR) which carries the same primitives used by the rest of the codebase. Dropped the draw-instructions dependencies entirely. No API or visual change — identical columns/rows/grid/text render.
- Internal helpers renamed: `toDrawAlign` → `toPaintAlign` (mapping now produces `"start" | "center" | "end"` to match PaintText.text_align and Canvas 2D textAlign spelling; the old "middle" spelling is gone).
- Added a small `makeCanvasFontRef(family, size, weight)` helper that encodes table text as a `canvas:<family>@<size>:<weight>` font_ref per spec TXT03d.

This is the first step in retiring the `draw-instructions` family of packages in favour of `paint-instructions` (PaintText made draw-instructions' only non-overlapping feature — text rendering — redundant).

