# `coding_adventures_barcode_1d`

Pure Dart facade unifying all six 1D barcode encoders (`codabar`, `code128`,
`code39`, `ean13`, `itf`, `upca`) with `coding_adventures_barcode_layout_1d`,
`coding_adventures_paint_instructions`, and `coding_adventures_paint_vm_ascii`.

## API

- `currentBackend` (`'ascii'`), `packageVersion` (`'0.1.0'`)
- `enum Symbology { codabar, code128, code39, ean13, itf, upca }`
- `Barcode1DOptions` (`symbology`, `sceneOptions`, `codabarStart`, `codabarStop`,
  `asciiOptions`)
- `normalizeSymbology(String raw)` — ASCII-only folding and `-`/`_` stripping;
  empty/whitespace defaults to `Symbology.code39`.
- `buildScene(String data, [Barcode1DOptions? options])`
- `buildSceneForSymbology(String symbology, String data, [Barcode1DOptions? options])`
- `renderAscii(String data, [Barcode1DOptions? options])`
- `renderAsciiForSymbology(String symbology, String data, [Barcode1DOptions? options])`
- `renderAsciiWithOptions(String data, AsciiOptions asciiOptions, [Barcode1DOptions? options])`

## 5-Class Security Showcase

1. **Zero Ambient Authority (`capabilities: []`)**: No filesystem, network,
   raster, native font, device, or process authority.
2. **ASCII-Only Normalization**: Folds strictly `0x41..0x5A` -> `a..z` after
   `.trim()`, preventing Unicode Kelvin `'K'` (U+212A) or locale-folding
   confusion.
3. **Input Size Bounds (CWE-400)**: Rejects symbology names exceeding
   `maxSymbologyNameLength` (`256`) and payloads exceeding
   `maxBarcodeDataLength` (`65536`) before allocating or invoking encoders.
4. **Closed Error Boundary & Zero Payload Reflection (Standing Rule #20)**:
   Wraps all sibling encoder (`CodabarError`, `Code128Error`, `Code39Error`,
   `Ean13Error`, `ItfError`, `UpcAError`), layout (`Barcode1DV1Error`), and
   backend (`PaintVmAsciiErr`) failures into closed `sealed class Barcode1DError`
   variants emitting static messages from `messages.dart` only.
5. **Immutable Options & State Isolation**: `Barcode1DOptions` and facade
   operations hold no mutable shared state across calls.
