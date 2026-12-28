## 0.2.0 — 2026-12-28 — the label text backend is injected

- **Breaking:** `layout_barcode_1d` takes `Option<&dyn LabelShaper>` and returns
  `Result<PaintScene, Barcode1DError>`. `FontStackLabelShaper` adapts any
  `text-interfaces` resolver, metrics and shaper (UI97 brick 24, #24136).
- The `text-native` dependency is gone, so the crate builds for
  `wasm32-unknown-unknown`. A dependency-scan test pins the normal closure.
- A label over 4096 characters is refused before shaping, and the shaper's
  answer is checked for glyph count and finite geometry.
- Module counts that overflow `u32` are now `ModuleCountOverflow` instead of a
  debug panic or a wrapped value.

