## 0.1.0

- Initial Dart lane of the pure `barcode-1d` facade
  (`coding_adventures_barcode_1d`, `capabilities: []`): unifies `codabar`,
  `code128`, `code39`, `ean13`, `itf`, and `upca` with `barcode-layout-1d`,
  `paint-instructions`, and `paint-vm-ascii` rendering.
- Enforces ASCII-only case folding in `normalizeSymbology` (rejecting non-ASCII
  lookalikes such as U+212A Kelvin `'K'`), length bounds on symbology names
  (`256`) and barcode payloads (`65536`), Codabar default guards (`"A"`/`"A"`),
  and closed `sealed class Barcode1DError` wrapping of all sibling encoder,
  layout, and backend errors with zero caller payload reflection.
- Verified against all `barcode-1d-facade-v1` conformance vectors, 5-Class
  Security Showcase, 200-case PRNG property tests, and 10,000-iteration fuzz
  loop.
