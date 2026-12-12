# Changelog — mermaid-diagram-ir-json

## [0.1.0] - Unreleased

Initial release (MD04).

- `convert(&str, &Bounds) -> Conversion`: Mermaid `flowchart`/`graph` and
  `stateDiagram` to a versioned, bounded, deterministic JSON envelope whose
  `diagram` member is shaped like the TypeScript `GraphDiagram`.
- Explicit `unsupported` result for every other recognised family (not parsed).
- Structured `error` results with source spans: size/count/length/depth/output
  bounds, XML-illegal input, parser errors, contained parser panics, reserved
  flowchart statements the parser would silently misread, invalid references and
  allow-listed style values.
- Hand-written deterministic JSON writer; HTML-safe and bidi-safe escaping.
- Source SHA-256, bridge and parser versions in every envelope.
