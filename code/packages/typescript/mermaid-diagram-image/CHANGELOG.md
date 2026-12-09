# Changelog

## [0.1.0] - 2026-12-09

### Added

- `readEnvelope`: validate an MD04 envelope (schema version, status, bounds, id
  uniqueness, edge references, label characters, allow-listed styles) and map it
  to the TypeScript `GraphDiagram`.
- `renderEnvelope` / `renderAccepted`: layout, paint and SVG for a graph diagram,
  returning a `DiagramArtifact` (scene, SVG, content-hash file name, alt text,
  relationship summary, density flag) or a typed `DiagramFallback`.
- `validateSvgDialect`: allow-list validator for the published SVG, with negative
  controls for scripts, `foreignObject`, event attributes, hrefs, style, external
  `url()`, comments/DOCTYPE and malformed markup.
- `describeAlt` / `describeRelations`: deterministic text alternative and a
  plain-text relationship list.
- `createDiagramProvider`: the narrow interface Forme pages use, with an injected
  `MermaidIrSource`, per-source memoisation, source-hash binding of envelopes and
  an opt-in `requireDiagrams` release mode.
