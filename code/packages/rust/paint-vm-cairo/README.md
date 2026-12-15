# paint-vm-cairo

Cairo backend for the Paint VM runtime.

This crate renders `paint-instructions::PaintScene` values through native
Cairo on Linux and BSD targets. Other desktop targets keep a deterministic
software smoke renderer so the runtime can still compile and exercise Cairo
selection behavior without requiring Cairo DLL/framework installation.

## Status

| Area | Status |
|------|--------|
| Native Cairo image surface | Implemented on Linux/BSD via `cairo-rs` |
| Rect, line, ellipse, path | Implemented, except SVG `ArcTo` lowering |
| Clip, group transform, layer opacity | Implemented natively |
| Image pixels | Implemented for `ImageSrc::Pixels` |
| Linear / radial gradients | Implemented for fills and strokes referenced by `url(#id)` |
| Text | Degraded, uses Cairo toy text API |
| Glyph runs | Linux accepts only the paired `cairo:` font recipe; Cairo glyph APIs still have no full shaping integration |
| Layer filters / blend modes | Not implemented |

## Linux Dependencies

Native builds require Cairo development headers:

```bash
sudo apt-get install -y libcairo2-dev
```

Pango/HarfBuzz integration is intentionally not part of this first slice. On
Linux the paired `text-native-cairo` stage shapes printable ASCII/LTR text and
this renderer uses the matching family/weight/slant recipe for those glyph
IDs. Bindings from other glyph namespaces are refused instead of reinterpreted.
This first slice does not implement kerning, ligatures, bidi, complex scripts,
or font fallback. CoreText glyph IDs passed to the Cairo renderer on macOS and
other native non-Linux combinations are not yet identity-checked; those host
paths are outside this baseline.

## Runtime Use

```rust
let backend = paint_vm_cairo::renderer();
let pixels = backend.render(&scene)?;
```

For backend selection, register this renderer with `paint-vm-runtime`. Exact
text selection will reject Cairo for now unless degraded text is allowed.
