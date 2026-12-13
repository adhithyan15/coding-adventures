# mermaid-diagram-image

The pure half of [MD05](../../../specs/MD05-mermaid-diagram-images.md): turn the
JSON envelope printed by the Rust Mermaid bridge
([MD04](../../../specs/MD04-mermaid-diagram-ir-bridge.md)) into a static SVG
image with native SVG title and description, short `alt` text and a complete
textual relationship summary, ready to be placed on a page with `<img>`.

```text
MD04 envelope JSON
  -> readEnvelope        validate schema, bounds, ids, references, styles
  -> layoutGraphDiagram  diagram-layout-graph
  -> diagramToPaint      diagram-to-paint  (a PaintScene)
  -> renderToSvgString   paint-vm-svg
  -> validateSvgDialect  allow-list: no script, href, style, foreignObject ...
  -> DiagramArtifact { scene, svg, fileName, title, description, alt, relations, dense }
```

It holds **no host authority** (`required_capabilities.json` is empty). Where
the envelope comes from is an injected `MermaidIrSource`; the application binds
it (a committed envelope cache today, a process adapter for
`mermaid-to-diagram-ir` later, an in-process TypeScript parser in the long-term
stack). That is what lets the same page markup survive the swap (MD05 §5).

The artifact keeps the `PaintScene` beside the SVG text: SVG is one surface
encoding; the same scene can be handed to a native Paint VM.

## Usage

```ts
import { createDiagramProvider, type MermaidIrSource } from "@coding-adventures/mermaid-diagram-image";

const irSource: MermaidIrSource = {
  // application boundary: read a cache file or run the bridge
  envelopeFor: (source, sha256) => lookup(sha256),
};
const provider = createDiagramProvider({
  irSource,
  assetBase: "/site/diagrams",
  requireDiagrams: false,
  requireAccessibleDiagrams: true,
});

const figure = provider.figure(mermaidSource);
if (figure.kind === "image") {
  // <img src={figure.src} alt={figure.alt} width={figure.width} height={figure.height}>
  // plus figure.title, figure.description and every figure.relations line
} else {
  // figure.reason / figure.message: show the source as code with a visible note
}
for (const { fileName, svg } of provider.assets()) { /* emit as a route */ }
```

`renderEnvelope(text)` is the same pipeline without the provider.

## Guarantees

* Deterministic: same envelope, same bytes. The file name is the first 16 hex
  characters of the SHA-256 of the SVG bytes.
* Never throws on bad input (except `requireDiagrams` or
  `requireAccessibleDiagrams`); every failure is a
  `DiagramFallback` with a reason: `no_ir`, `unsupported_family`, `parse_error`,
  `unsupported_syntax`, `bound_exceeded`, `invalid_envelope`, `invalid_svg`.
  Accessibility rejection is a build error with `invalid_accessibility` when the
  release gate is enabled.
* The release accessibility gate requires an authored semantic title, useful
  title-derived or authored alt text, a non-empty description and the complete
  ordered relationship list.
* An envelope built from different source text than the fence being rendered is
  refused (`invalid_envelope`), so a stale cache can never draw the wrong picture.
* Bounds (`DEFAULT_BOUNDS`) are checked before the work they protect.

## Known gaps

Labels use the generic `sans-serif` family (an `<img>` SVG cannot load web
fonts) and boxes are sized from estimated text width; outlined text is MD05
slice 3. Composite states and subgraphs are refused (`unsupported_syntax`)
because the TS IR has no groups yet.

## Tests

`npm test` (node:test). Fixtures are real envelopes produced by the Rust
`mermaid-to-diagram-ir` CLI from the neighbouring `.mmd` files; regenerate with
`mermaid-to-diagram-ir tests/fixtures/<name>.mmd > tests/fixtures/<name>.envelope.json`.
