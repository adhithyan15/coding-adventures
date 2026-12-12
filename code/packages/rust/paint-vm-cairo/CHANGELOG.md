# Changelog

## Unreleased

- Preserve and validate the Linux Cairo font recipe carried by native glyph
  runs; reject glyph bindings produced by other backend domains.
- Return a render error for decoded NUL font families instead of allowing a
  Cairo C-string conversion panic.

- Apply optional `PaintClip` paths through native Cairo save/clip/restore
  semantics, with pixel acceptance beyond conservative clip bounds.

## 0.1.0

- Added native Linux/BSD Cairo image-surface rendering through `cairo-rs`.
- Added deterministic non-Cairo fallback rendering for non-Linux/BSD targets.
- Added runtime descriptor capabilities and selection tests.
- Added linear and radial gradient rendering through native Cairo patterns and
  deterministic software sampling for the fallback path.
- Added smoke coverage for rects, clipping, text visibility, and runtime
  degraded-text opt-in.
