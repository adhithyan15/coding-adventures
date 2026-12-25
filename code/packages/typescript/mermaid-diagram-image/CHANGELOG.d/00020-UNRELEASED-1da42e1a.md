## [Unreleased]

### Added

- Carry authored accessibility title, description and alt text from MD04 into
  the typed graph IR and image artifact. Release callers can enable
  `requireAccessibleDiagrams` to reject missing/generic alternatives or
  incomplete relationship explanations.
- Emit the same semantic title and description as native, XML-escaped SVG
  `<title>` and `<desc>` content for standalone image use.
- Link native `<figure>`, title, description, relationship list and dense local
  scroll instructions with unique IDs in the products Markdown renderer.
- Keep wide diagrams at natural size in a local scroll region and flag widths
  above the 288px mobile text column instead of shrinking labels below 16px.

### Fixed

- Use 16px default graph label text with taller nodes and more horizontal
  padding to prevent the larger labels from running into node borders.

### Security

- SVG dialect validator: replace the attribute denylist with a per-element
  allowlist derived from `paint-vm-svg` output; require root `xmlns` to equal the
  SVG namespace; reject repeated attributes and malformed closing tags such as
  `</svg foo>`.
- `createDiagramProvider().figure()` refuses a fence source over `MAX_SOURCE_BYTES`
  (64 KiB) with `bound_exceeded` before encoding oversized strings or hashing.
- `boundedSourceSha256` applies the same exact UTF-8 byte limit after an early
  UTF-16 code-unit guard, keeping the encoded copy bounded.

