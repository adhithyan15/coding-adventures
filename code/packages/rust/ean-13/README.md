# ean-13 (Rust)

EAN-13 encoder that emits shared barcode runs and a
backend-neutral `PaintScene`.

It takes 12 digits and computes the check digit, or 13 digits and verifies it.

## Where it sits

```text
input
  -> ean-13: normalize + encode + expand into runs
  -> barcode-layout-1d
  -> PaintScene
  -> paint VM backend
```

`barcode-1d` is the higher-level package that routes to this crate and renders
pixels.

## Usage

The main functions are `normalize_ean13`, `encode_ean13`, `expand_ean13_runs`, `layout_ean13`.
`PaintBarcode1DOptions` comes from `barcode-layout-1d`, so depend on both.

```rust,ignore
use barcode_layout_1d::PaintBarcode1DOptions;
use ean_13::{layout_ean13, LabelShaper};

// Bars only: no text backend is needed.
let bars = layout_ean13("400638133393", &PaintBarcode1DOptions::default(), None)?;

// With the human-readable line: the application lends a text backend.
fn with_label(labels: &dyn LabelShaper) -> Result<(), String> {
    let mut options = PaintBarcode1DOptions::default();
    options.render_config.include_human_readable_text = true;
    let labelled = layout_ean13("400638133393", &options, Some(labels))?;
    Ok(())
}
```

`LabelShaper` measures the text under the bars. This crate has no text backend
of its own; `FontStackLabelShaper` adapts one (see the `barcode-layout-1d`
README). Asking for text while passing `None` is an error.
