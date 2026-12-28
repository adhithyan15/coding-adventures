# barcode-1d

High-level Rust pipeline for 1D barcodes.

Pipeline:

`symbology package -> barcode-layout-1d -> PaintScene -> backend-specific Paint VM -> PixelContainer -> PNG`

Supported Rust symbologies in this package:

- Codabar
- Code 128 (Code Set B)
- Code 39
- EAN-13
- ITF
- UPC-A

Backend selection:

- Windows: `paint-vm-direct2d`
- macOS / Apple targets: `paint-metal`
- other hosts: scene construction works, but native pixel rendering is reported as unavailable until a backend is wired

## Human-readable text

This library has no text backend of its own. Every `build_scene*` and
`render_*` function takes `label_shaper: Option<&dyn LabelShaper>`; pass `None`
for bars only. To draw the label, the application builds a native stack and
lends it (see the `barcode-layout-1d` README):

```rust,ignore
let labels = FontStackLabelShaper::new(&resolver, &metrics, &shaper);
let png = render_png("HELLO-123", Some(&options), Some(&labels))?;
```
