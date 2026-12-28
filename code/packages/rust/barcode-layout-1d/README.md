# barcode-layout-1d

Shared layout crate for linear barcode symbologies in Rust.

This crate owns the reusable seam between symbology logic and paint backends:

```text
symbology rules
  -> Barcode1DRun[]
  -> barcode-layout-1d
  -> PaintScene
  -> paint VM backend
  -> PixelContainer
  -> PNG / other codec
```

It mirrors the role of the TypeScript `barcode-1d` package, but translates
into `PaintScene` so Rust barcodes feed the newer paint pipeline instead of the
legacy draw-instructions stack.

## Portable v1 entry points

`expand_binary_v1`, `expand_width_v1`, `compute_layout_v1`, and
`project_scene_v1` implement the bounded, language-neutral contract in
`code/specs/barcode-layout-1d-v1.md`. They use stable error identifiers,
checked integer geometry, canonical string metadata, and fresh owned results.

The portable scene projector is rectangle-only. Both human-readable text
request forms fail with `human-readable-text-unsupported` before any backend
work.

## Human-readable text is injected

`layout_barcode_1d(runs, options, label_shaper)` is the one entry point that
measures text. This crate does not depend on any native text stack, so it builds
for `wasm32-unknown-unknown`; the application lends it a `LabelShaper`.

Bars only:

```rust,ignore
let scene = layout_barcode_1d(&runs, &options, None)?;
```

With a native backend, assembled at the application boundary (which is the only
place that depends on `text-native`):

```rust,ignore
let (resolver, metrics, shaper) =
    (NativeResolver::new(), NativeMetrics::new(), NativeShaper::new());
let labels = FontStackLabelShaper::new(&resolver, &metrics, &shaper);
let scene = layout_barcode_1d(&runs, &options, Some(&labels))?;
```

`FontStackLabelShaper` accepts any `text-interfaces` resolver, metrics and shaper
that share a font handle type. Failures are a `Barcode1DError`:

| Variant | Meaning |
| --- | --- |
| `Invalid` | bad runs, symbols or render configuration, including a font size over 8192 |
| `MissingLabelShaper` | text enabled but `None` was passed |
| `ModuleCountOverflow` | run, symbol or quiet-zone widths exceed `u32` |
| `LabelTooLong` | label over 4096 characters, whether or not text is drawn |
| `NonFiniteScene` | scene width or height would be infinite |
| `Text` | the resolver or shaper refused or failed |
| `InvalidTextMeasurement` | non-finite geometry, negative line height, or over 16384 glyphs |

`tests/dependency_scan.rs` fails if a new crate enters the normal dependency
closure.

`total_modules(runs)` returns `Option<u32>`: `None` if the widths do not fit.
