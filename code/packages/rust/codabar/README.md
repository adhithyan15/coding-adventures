# codabar (Rust)

Codabar encoder that emits shared barcode runs and a
backend-neutral `PaintScene`.

Input is upper-cased. If it does not already begin and end with a guard
(`A` to `D`), `start` and `stop` are added; each defaults to `A`.

## Where it sits

```text
input
  -> codabar: normalize + encode + expand into runs
  -> barcode-layout-1d
  -> PaintScene
  -> paint VM backend
```

`barcode-1d` is the higher-level package that routes to this crate and renders
pixels.

## Usage

The main functions are `normalize_codabar`, `encode_codabar`, `expand_codabar_runs`, `layout_codabar`.
`PaintBarcode1DOptions` comes from `barcode-layout-1d`, so depend on both.

```rust,ignore
use barcode_layout_1d::PaintBarcode1DOptions;
use codabar::{layout_codabar, LabelShaper};

// Bars only: no text backend is needed.
let bars = layout_codabar("40156", Some("B"), Some("D"), &PaintBarcode1DOptions::default(), None)?;

// With the human-readable line: the application lends a text backend.
fn with_label(labels: &dyn LabelShaper) -> Result<(), String> {
    let mut options = PaintBarcode1DOptions::default();
    options.render_config.include_human_readable_text = true;
    let labelled = layout_codabar("40156", Some("B"), Some("D"), &options, Some(labels))?;
    Ok(())
}
```

`LabelShaper` measures the text under the bars. This crate has no text backend
of its own; `FontStackLabelShaper` adapts one (see the `barcode-layout-1d`
README). Asking for text while passing `None` is an error.
