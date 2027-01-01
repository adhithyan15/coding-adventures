# Barcode 1D Facade Conformance Corpus (`barcode-1d-facade-v1`)

Language-neutral conformance corpus for the pure `barcode-1d` facade unifying
six 1D barcode symbologies (`codabar`, `code128`, `code39`, `ean13`, `itf`,
`upca`) over `barcode-layout-1d`, `paint-instructions`, and `paint-vm-ascii`.

## Frozen Semantics

1. **Symbology Normalization (`normalizeSymbology`)**:
   - Rejects raw strings longer than `256` chars with `inputTooLarge` before
     trimming or allocating.
   - Empty or whitespace-only input defaults to `"code39"`.
   - Trims surrounding whitespace, strips `'-'` and `'_'`, and performs
     **ASCII-only** case folding (`0x41..0x5A -> a..z`, rejecting non-ASCII
     lookalikes such as Kelvin `'K'` U+212A).
   - Accepts strictly: `codabar`, `code128`, `code39`, `ean13`, `itf`, `upca`.
2. **Scene Construction (`buildScene` / `buildSceneForSymbology`)**:
   - Rejects payloads longer than `65536` chars with `inputTooLarge`.
   - Codabar defaults to guards `"A"` / `"A"` and forwards custom `start` /
     `stop` guards to `layoutCodabar`.
   - Wraps all sibling encoder errors in `encoderFailure` and layout errors in
     `layoutFailure` with zero caller payload reflection.
3. **ASCII Rendering (`renderAscii` / `renderAsciiForSymbology` / `renderAsciiWithOptions`)**:
   - Renders non-empty multi-line terminal text output via `paint-vm-ascii`
     (full-block glyphs `U+2588`); wraps `PaintVmAsciiErr` as
     `asciiBackendFailure`.

## Files

- `schema.json` — JSON Schema for `cases.json`.
- `cases.json` — 40 literal conformance vectors.
- `CHANGELOG.d/` — Sharded CI-S20 changelog entries.
