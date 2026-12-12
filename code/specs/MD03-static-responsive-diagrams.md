# MD03 — Static responsive diagrams

## Purpose

A reader should see a diagram, understand its labels and relationships, and
use it on a phone without enabling JavaScript. Mobile is a first-class consumer
of the document pipeline. Responsive design is an acceptance requirement, not a
later styling pass. This contract applies to Forme's eventual Mermaid integration
and to other text-to-diagram producers targeting the web.

This is a design contract. It does not certify an implemented Mermaid-to-Forme
pipeline. Implementation and qualification are tracked in
[issue #21036](https://github.com/adhithyan15/coding-adventures/issues/21036).

## Pipeline and ownership

```text
Markdown mermaid fence (TE04 FencedBlockNode)
  -> injected build-time diagram provider
  -> our Mermaid parser -> Diagram IR -> layout -> PaintScene
  -> qualified SVG backend -> validated static asset + document figure
  -> HTML + CSS + SVG + textual explanation, with no browser runtime
```

Use our actual Mermaid engine and its explicitly qualified syntax subset.
Recognizing a diagram header is not evidence that its syntax or layout is
supported. Unsupported or malformed input produces a bounded diagnostic and
escaped source fallback in preview; release builds configured to require diagrams
fail rather than silently publishing code as a successful diagram.

Parser, layout and paint operations receive values and narrow injected services.
They do not open files, launch processes, discover fonts or fetch resources through
ambient host APIs. The build host binds adapters with exact resource grants from
`required_capabilities.json`; filesystem, subprocess and network access remain
separate, explicitly scoped capabilities. A renderer does not widen grants to make
an input succeed. Static analysis and sandbox negative controls independently
check these boundaries, and unresolved analysis is not a clean result.

The Rust parser and native paint pipeline and the TypeScript SVG backend need an
explicit, versioned bridge. A transport must validate its schema, bounds and
semantics. Native font glyph IDs are **not Unicode codepoints**. A glyph-bearing
scene cannot be rendered by converting those IDs into character references.
Use qualified glyph outlines/font resolution or a deliberately selected semantic
text path with measured, qualified fonts. Preserve source labels and relationships
separately for accessibility even when visible text uses outlines. Define font
licensing and asset ownership before embedding fonts or outlines.

## SVG viewport foundation

The TypeScript `paint-vm-svg` root must include intrinsic `width` and `height`,
`viewBox="0 0 W H"`, and `preserveAspectRatio="xMidYMid meet"`. Scene coordinates
remain unchanged. CSS can then resize the viewport without clipping the scene or
distorting its geometry. All dimensions must be finite and non-negative; invalid
dimensions throw `RangeError`. Zero-sized scenes are valid empty viewports and
are not useful diagram output. The diagram provider requires positive dimensions.

The generic backend does not set page CSS or promise readable diagram layout.
A `viewBox` alone is insufficient: a 1,600-pixel scene shrunk to 288 pixels can
have perfectly scaled geometry and unreadable labels.

## Mobile document contract

1. Design and test the smallest supported viewport first: 320 CSS pixels.
   Also verify 360, 390, 768 and 1280 pixels, portrait and landscape, and light
   and dark themes. Test browser JavaScript disabled, touch, keyboard focus,
   browser text zoom and reflow equivalent to 400% zoom at a 1280-pixel viewport.
2. The page must not overflow horizontally. Diagrams must not overlap adjacent
   content, distort aspect ratio, clip labels or arrowheads, or hide relationships.
   Flex/grid ancestors and figure containers need appropriate minimum sizing;
   `overflow: hidden` on the page is not a fix.
3. Prefer layout choices and measured label wrapping that fit narrow screens.
   Do not rewrite author-specified direction or topology silently. Any alternate
   narrow layout must retain all nodes, edges, group membership and ordering
   constraints. Break opportunities, long unbroken labels, Unicode, RTL and
   actual font metrics belong in layout tests, not only character-count estimates.
4. Visible labels target at least 16 CSS pixels at default zoom. Never meet a
   no-overflow assertion by shrinking text below the qualified readable size.
   Measure rendered geometry; source `font-size` is not the final on-screen size.
5. If a diagram cannot fit while preserving meaning and readability, contain
   scrolling within an explicitly labelled, keyboard-focusable diagram region.
   Supply visible scroll instructions, focus styling, a static full-size asset
   link and a complete textual relationship summary. Touch users must be able to
   scroll the region without trapping vertical page navigation. Local overflow is
   a documented density fallback, not the default mobile layout.
6. Each figure has a meaningful caption and accessible name/description, with
   unique IDs per occurrence. An image `alt` or SVG title alone does not explain
   a complex graph: include its relationships in ordinary document text. Escaped
   source may be offered in native `details`, but source is not the only explanation.
7. Dark mode, high contrast and print must retain visible connectors, arrowheads,
   labels and focus outlines. Information cannot depend on color alone. Reserve
   intrinsic aspect-ratio space to avoid layout shifts; no client layout pass is
   required to reveal or size the diagram.

## Generated SVG boundary

The diagram provider emits a restricted SVG dialect with no scripts, event
attributes, `foreignObject`, external references, remote fonts/images or URL
fetches. Only validated local fragment references are allowed. Namespace all
definition IDs deterministically per document occurrence, and verify every
reference resolves within that asset/figure. XML escaping alone does not enforce
these rules. Generic Paint VM image/paint support is not an SVG sanitizer.

Bound input bytes, nodes/edges, nesting, label length, layout work/time, output
bytes and diagnostics before exposing author-controlled diagrams. Malformed,
cyclic, disconnected, huge and unsupported inputs must terminate predictably.
Source, options, engine/bridge versions and font inputs participate in build
identity. Equivalent inputs produce deterministic output; repeated diagrams on
one page must not collide or leak state.

## Evidence required for integration

Unit/conformance tests, hostile cases, property tests, recorded fuzz cases,
locked sandbox simulation and strict quality checks are distinct evidence. Bind
results to the exact source/artifact and declared/detected/observed capability
scope. Include negative controls. Do not count a missing gate as a pass or label
the whole diagram stack qualified because a viewport test passed.

Actual browser checks must inspect transformed label/shape/edge bounds and page
overflow, not just compare SVG strings or screenshots. Include wide and tall
scenes, long labels, Unicode/RTL, dense graphs, cycles, multiple diagrams,
unsupported syntax and adversarial SVG-like text. Record screenshots and browser
version alongside geometry assertions; manually inspect representative mobile
and desktop output. Test that a deliberately missing `viewBox`, clipped label,
duplicate ID or forbidden external resource is caught by its owning check.

The viewport foundation can ship independently with unit tests and browser
scaling evidence. It does not replace the later end-to-end Mermaid, typography,
accessibility, capability and mobile interaction gates above.

## Relationship to existing specifications

- [MD05](MD05-mermaid-diagram-images.md) is the first implementation path (build-time
  SVG images from our Mermaid engine) and the plan for a pure-TypeScript stack.
- [MD01](MD01-gfm-mermaid-paint-pipeline.md) is an architecture audit at its stated
  historical commit. TE04 now supplies `FencedBlockNode`; current HTML rendering
  still needs the build-time provider rather than a new fence AST primitive.
- [DG00](DG00-diagram-ir.md), [DG02](DG02-diagram-layout-graph.md),
  [DG03](DG03-diagram-to-paint.md) and
  [DG04](DG04-mermaid-compatibility.md) own diagram semantics and compatibility.
- [P2D00](P2D00-paint-instructions.md) and [P2D01](P2D01-paint-vm.md) own paint
  instructions and execution. Extend them only for demonstrated representation
  gaps; viewport sizing belongs to the SVG backend, and page containment to the
  document consumer.
