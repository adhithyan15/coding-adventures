# code39

Dependency-free Code 39 encoder that emits shared barcode runs and paint-ready
layout output.

This crate now follows the paint pipeline:

```text
input
  -> normalize + encode
  -> expand into Code 39 barcode runs
  -> barcode-layout-1d
  -> PaintScene
  -> paint VM backend
  -> PixelContainer
  -> PNG / other codec
```

Human-readable text is measured by a `LabelShaper` the caller injects; this
crate has no text backend of its own and builds for `wasm32-unknown-unknown`.

```rust,ignore
// Bars only.
let scene = layout_code39("HELLO", &PaintBarcode1DOptions::default(), None)?;
```

To draw the label, set `include_human_readable_text` and pass `Some(&shaper)`,
for example a `FontStackLabelShaper` built from a native resolver, metrics and
shaper at the application boundary (see the `barcode-layout-1d` README).

The `layout_code39()` convenience function stops at `PaintScene` so Metal,
Direct2D, GDI, and future native extension bridges can all consume the same
output.

## Parity with the old web page

`tests/ui97_parity.rs` compares this crate with what the TypeScript Code 39
Visualizer showed (UI97 §4.1, P1 and P2). The expected values, and the one
documented divergence (values over 4096 characters are refused), are described
in `code/specs/data/ui97-parity/README.md`.
