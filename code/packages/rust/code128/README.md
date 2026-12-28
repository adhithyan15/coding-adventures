# code128 (Rust)

Code 128 encoder for Code Set B (printable ASCII, 32 to 126) that emits shared barcode runs and a
backend-neutral `PaintScene`.

It adds the Code Set B start symbol, the mod-103 checksum and the stop symbol.

## Where it sits

```text
input
  -> code128: normalize + encode + expand into runs
  -> barcode-layout-1d
  -> PaintScene
  -> paint VM backend
```

`barcode-1d` is the higher-level package that routes to this crate and renders
pixels.

## Usage

The main functions are `normalize_code128_b`, `encode_code128_b`, `expand_code128_runs`, `layout_code128`.
`PaintBarcode1DOptions` comes from `barcode-layout-1d`, so depend on both.

```rust,ignore
use barcode_layout_1d::PaintBarcode1DOptions;
use code128::{layout_code128, LabelShaper};

// Bars only: no text backend is needed.
let bars = layout_code128("Hello 123", &PaintBarcode1DOptions::default(), None)?;

// With the human-readable line: the application lends a text backend.
fn with_label(labels: &dyn LabelShaper) -> Result<(), String> {
    let mut options = PaintBarcode1DOptions::default();
    options.render_config.include_human_readable_text = true;
    let labelled = layout_code128("Hello 123", &options, Some(labels))?;
    Ok(())
}
```

`LabelShaper` measures the text under the bars. This crate has no text backend
of its own; `FontStackLabelShaper` adapts one (see the `barcode-layout-1d`
README). Asking for text while passing `None` is an error.
