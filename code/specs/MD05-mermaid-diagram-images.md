# MD05 — Mermaid diagrams as build-time images, and the road to a pure-TypeScript Mermaid stack

## Purpose

Forme pages need Mermaid diagrams today, and Forme's long-term job is wider than
the web: the same document pipeline must one day drive native render surfaces
(Skia, Metal, Direct2D, Cairo, GDI, wgpu, terminal). That is why every layer
here is a separate package. This document records what can render a Mermaid
diagram *now*, picks the image format, and defines two paths:

* **(a) near term** — a Mermaid fence (or `.mmd` file) is turned at build time
  into a static image asset by the packages that already exist, and the page
  references it with an ordinary `<img>`;
* **(b) long term** — a pure-TypeScript Mermaid stack (lexer, parser, IR, layout,
  paint) that Forme calls directly and that feeds *any* `paint-vm-*` surface;
* **(c)** how (a) is replaced by (b) without touching page markup or the
  published image URL scheme.

Relationship to other documents: [MD01](MD01-gfm-mermaid-paint-pipeline.md) is the
architecture audit this builds on; [MD03](MD03-static-responsive-diagrams.md) owns
the responsive and accessibility acceptance rules every figure here must meet;
[MD04](MD04-mermaid-diagram-ir-bridge.md) (PR #21079) owns the Rust-to-JSON
transport this document consumes; [DG00](DG00-diagram-ir.md)–[DG04](DG04-mermaid-compatibility.md)
own diagram semantics; [PF02](PF02-every-page-responsive-acceptance.md) is the
page-level responsive gate. Tracking: issue #21036.

## 1. Findings: what renders today

Verified against `origin/main` at `1115984aeb0` plus the MD04 branch
(`claude/mermaid-ir-bridge`, binary built locally).

### 1.1 Rust

| Piece | State |
|-------|-------|
| `mermaid-lexer`, `mermaid-parser` | Recognise ~24 diagram headers (`MermaidDiagramType::canonical_id`). Per-family ASTs exist for pie, sankey, gitgraph, er, c4, sequence, state, quadrant, xychart, gantt. `parse_to_diagram` lowers **flowchart and state** to `diagram-ir::GraphDiagram`. The flowchart parser is a small subset (see MD04 "Known parser limits"). |
| `diagram-layout-*`, `diagram-to-paint` | Layout crates exist for graph, hierarchy, sequence, chart, grid and more; `diagram-to-paint` lowers a layouted diagram to `paint-instructions`. |
| Backends | `paint-vm-{skia,cairo,metal,direct2d,gdi,wgpu,…}`, `paint-codec-png`. **No Rust `paint-vm-svg`.** |
| Text | `diagram-to-paint` takes a `TextShaper`/`FontMetrics`/`FontResolver` triple. The only shipped implementation is `text-native-coretext` (Apple). `text-native` documents Windows (DirectWrite) and Linux (Pango) as *not yet implemented*. |
| CLI / example binaries | `diagram-to-paint/examples/mermaid_flowchart.rs` and `mermaid_pie.rs`: Mermaid → Metal → PNG, `#[cfg(target_vendor = "apple")]` only; on any other host `main` panics. **No Linux-runnable Mermaid-to-image binary exists on `main`.** MD04's `mermaid-to-diagram-ir` (open PR) stops at JSON. |
| Rust → PNG with text on Linux CI | **Not possible today** (no shaper/font path). The missing piece is a non-Apple `TextShaper`+`FontResolver`, or glyph outlines through `font-parser` → `path-raster` (P2D08). |

### 1.2 TypeScript

`diagram-ir` (`GraphDiagram` only: 4 shapes, `directed|undirected` edges, no
groups), `diagram-layout-graph`, `diagram-to-paint` (emits `text` instructions
with `canvas:` font refs), `paint-vm-svg` (root has `width`, `height`, `viewBox`,
`preserveAspectRatio` per MD03), `paint-vm-canvas`, `paint-vm-ascii`.
**TS has no Mermaid parser.** The graph chain
`GraphDiagram → layoutGraphDiagram → diagramToPaint → renderToSvgString` was run
end to end with an MD04 envelope for a flowchart and a state diagram while
writing this document, and produces valid SVG.

### 1.3 Families that can become an image today

| Family | Path | Notes |
|--------|------|-------|
| `flowchart` / `graph` | Rust parser → MD04 JSON → TS layout → paint → SVG | Subset only: `[]`, `()`, `(())`, `{}`, `-->`, `---`, `\|label\|`. `subgraph`, `classDef`, `style`, stadium, quoted labels are unsupported or misread (MD04). |
| `stateDiagram` | same | `--` as a transition label is a parse error today; composite states render flat (TS has no groups). |
| everything else | none | Pie, sequence, ER, gantt, … parse in Rust but have no TS IR, no bridge and no TS layout. `unsupported` envelope, escaped-source fallback (§3.7). |

### 1.4 MD01 status

MD01 is an audit, not an implementation. Its fenced-block seam now exists:
`document-ast` has `fenced_block` and the products docs renderer
(`code/sites/products/docs-markdown.ts`) handles `code_block` and `fenced_block`
as labelled code figures. Nothing in `main` consumed a `mermaid` fence before
this slice. MD01's native-backend table (Direct2D strong, Metal partial) is
unchanged and is the input to §4.

### 1.5 SVG or PNG

**Decision: SVG, referenced with `<img>`.**

| Concern | SVG via `<img>` | PNG |
|---------|-----------------|-----|
| CSP | No script runs in an SVG loaded as an image; works with `default-src 'none'; img-src 'self'` | same |
| Scaling / mobile | Vector, intrinsic ratio from `viewBox`; `max-width:100%; height:auto` | raster blur on zoom, needs 2x/3x variants |
| Producer on Linux CI | TS `paint-vm-svg` exists and was exercised | Rust has the codec but no text path on Linux (§1.1) |
| Size | small, compresses well | larger |
| Text | needs real fonts (see below) | baked in once rasterised |
| Determinism | byte-stable string output | depends on rasteriser/font |

Text is the one genuine SVG risk. An SVG loaded through `<img>` is an isolated
document: it **cannot** use the page's web fonts or stylesheet, so `<text>` is
drawn with whatever system font the generic family resolves to, and TS layout
sizes boxes from an *estimated* text width. Two consequences, both recorded as
gaps rather than hidden: (1) labels can be slightly wider or narrower than their
boxes on some systems; (2) text is not pixel-deterministic across viewers. The
fix is outlined glyph paths (`glyph_run`/`path` from `font-parser`) with measured
metrics, which also makes the same scene valid on native surfaces; it is
slice 3 in §6. PNG stays available as a *derived* export (social cards, RSS) once
a Linux text path exists; it is not the primary format.

## 2. Principles

1. **The image is a surface encoding, not the product.** The pipeline's stable
   output is a *diagram artifact*: validated IR, a `PaintScene`, and a semantic
   description (alt text, relationships). SVG bytes are one encoding of the scene.
   A native surface consumes the scene instead.
2. **Forme stays render-surface-neutral.** Forme sees one narrow interface
   (`DiagramProvider`, §3.2). It never imports a parser, a layout crate or a
   backend.
3. **Dependency injection at every seam; authority only at the edge.** Library
   code takes values and small interfaces (rules 16–19). Spawning the Rust
   binary, reading the cache and writing assets are application-boundary
   adapters with exact grants.
4. **Fail visibly and honestly.** An unsupported diagram never becomes a broken
   `<img>` and never silently becomes "success".

## 3. Path (a): build-time image assets

### 3.1 Flow

```text
mermaid fence | .mmd file                         (source text, UTF-8)
  -> MermaidIrSource (injected)                    returns the MD04 envelope JSON
       app boundary: spawn `mermaid-to-diagram-ir` OR read committed envelope cache
  -> validate envelope (schema_version, status, bounds)           [pure]
  -> map to TS GraphDiagram, validate references and strings      [pure]
  -> diagram-layout-graph -> diagram-to-paint -> PaintScene       [pure, existing]
  -> paint-vm-svg -> SVG text -> restricted-dialect validator     [pure, existing + new]
  -> DiagramArtifact { scene, svg, fileName, alt, relations }     [pure]
  -> Forme page renderer: <figure><img>...</figure> + asset route
```

Everything above the application boundary is a pure function of
`(source bytes, envelope bytes, options)`.

### 3.2 Interfaces

```ts
/** Narrow, consumer-shaped: the page renderer needs nothing else. */
interface DiagramProvider {
  figure(source: string): DiagramFigure;        // synchronous, pure after construction
}
type DiagramFigure =
  | { kind: "image"; src: string; width: number; height: number;
      alt: string; relations: readonly string[]; /* ordered, plain text */
      title: string | null }
  | { kind: "fallback"; reason: FallbackReason; note: string };

/** Application boundary supplies the IR; the pure package never spawns. */
interface MermaidIrSource {
  envelopeFor(source: string, sourceSha256: string): string | null;  // MD04 JSON text, or null if unavailable
}
```

Assets are collected by the provider (`assets(): {route, bytes}[]`, sorted by
route) and emitted by the site's render stage as ordinary routes; no stage writes
files itself.

### 3.3 Accessible name, description and relationship summary (MD03 §6)

* Every publishable diagram has a meaningful authored title, taken from the
  Mermaid diagram title or accessibility title. Empty titles and generic labels
  such as `Flowchart` or `6 nodes, 5 connections` do not qualify. A release
  configured to require diagrams fails closed when this title is missing.
* `alt` is a short useful alternative derived from the authored title. Counts
  may follow it, but counts alone are not acceptable. The release gate rejects
  empty, generic or title-less alternatives.
* The figure has a linked description and the complete `relations` list remains
  available as ordinary document text. The description may be authored or
  generated from the graph. `relations` contains one string per edge, in IR
  order, plus one line for every isolated node. The release gate checks that
  each node and edge is represented, including duplicate relationships.
* Use native `<figure>` / `<figcaption>` semantics. The figure's accessible
  name points to its authored title; its description points to the separate
  description paragraph. The complete relationship list is adjacent ordinary
  figure content, including inside a native disclosure when long. IDs are unique per occurrence and every
  `aria-labelledby` / `aria-describedby` reference resolves exactly once. Do
  not add redundant roles to native elements.
* The page renders the list as ordinary text inside the same `<figure>`:
  visible `<ul>` up to 12 relations, otherwise a native `<details>` whose
  `<summary>` states the count (the text stays in the DOM and is not source-only).
* The standalone SVG asset also carries XML-escaped native `<title>` and `<desc>`
  elements derived from the same typed metadata. The restricted SVG dialect
  allow-lists these two text-only elements; there are no generated ID references
  inside the SVG, so repeated inline assets cannot collide.
* A `<figcaption>` presents the authored title and concise caption at a minimum
  of 16 CSS pixels at default zoom. Test the computed size of both the title
  and full-size link in a built page so surrounding styles cannot shrink them.
  The escaped Mermaid source is offered in a second `<details>`.
* All text is HTML-escaped by the renderer; labels are data (MD04 "Strings").

### 3.4 Determinism, identity, caching

* The *build identity* of one image is the tuple
  `(source sha256, bridge version, parser version, renderer version, options)`;
  the envelope records the first three (MD04), `RENDERER_VERSION` is the fourth.
  Forme's stage cache keys on that tuple. The SVG itself carries no timestamps,
  paths or random ids, so equal identity gives equal bytes.
* **File name = first 16 hex chars of `sha256(svg bytes)`**, so the URL changes
  iff the bytes change: `/…/diagrams/<hash16>.svg`. Equal input on any machine
  yields the same name; identical diagrams on one page or across pages share one
  asset.
* The committed *envelope cache* (`data/diagrams/<source-sha256>.envelope.json`)
  makes a site build independent of a Rust toolchain. Its name is the hash of the
  source, so a changed fence can never read a stale envelope: the lookup misses.
  An envelope whose `parser.version`/`bridge.version` differ from the pinned ones
  is reported as stale by the refresh program, not silently used (release builds
  fail; preview builds warn).
* `refresh-diagrams.ts` treats the cache path as repository-controlled input.
  It rejects symbolic-link/non-directory ancestors and symbolic-link/non-regular
  targets before reading or writing, creates missing cache directories one at a
  time, and creates a new envelope exclusively with `O_NOFOLLOW` where the
  platform exposes it. Existing symbolic-link targets are rejected on every
  platform. These path-based checks reject links already present when checked;
  they do not confine concurrent replacement of cache ancestors or the final
  target. In particular, reads on platforms without `O_NOFOLLOW` can follow a
  final-target symlink raced between `lstat` and `open`.
  Before reading a cache file, it checks the opened regular descriptor's size
  against `DEFAULT_BOUNDS.maxEnvelopeBytes`; it reads in bounded chunks with a
  one-byte overflow sentinel and refuses if the file grows beyond that bound.
  A large cache file is never allocated in full before the envelope validator.
* Unchanged diagrams are therefore not re-rendered when the identity is
  unchanged.

### 3.5 Bounds

All enforced before the work they protect, none truncating:
source UTF-8 bytes (<= 64 KiB, with an early UTF-16 code-unit rejection before
encoding oversized strings), envelope bytes (<= 1 MiB), nodes (<= 200), edges
(<= 400), label chars (<= 200),
id bytes (<= 128), layout dimensions (each <= 4096 CSS px), SVG bytes (<= 256 KiB),
instructions in the scene (<= 5000). Exceeding any bound is a `bound_exceeded`
fallback. MD04's own (stricter-source) bounds apply upstream.

### 3.6 SVG dialect

The artifact must contain only: `svg`, `rect`, `path`, `ellipse`, `circle`, `line`,
`text`, `tspan`, `g`, `defs`, `clipPath`. Attributes are an explicit
**per-element allow-list** derived from what `paint-vm-svg` emits for diagram
scenes (geometry, fill/stroke, `font-*`, `text-anchor`, `transform`, `id`,
`role`, `aria-*`; the root also `xmlns`, `viewBox`, `width`, `height`,
`preserveAspectRatio`); any other attribute, a repeated attribute, or an allowed
attribute on the wrong element is rejected. The root `xmlns` must equal
`http://www.w3.org/2000/svg` exactly, and closing tags must be exactly `</name>`.
No `script`, `foreignObject`, `style`, `image`,
`use`, event attributes (`on*`), `href`/`xlink:href`, `url(` other than local
`#fragment`, or `<!ENTITY`. The validator is a negative-controlled check
(each forbidden construct has a test that must be rejected). Text content and
attribute values are XML-escaped by `paint-vm-svg`; the validator re-checks
because generic Paint VM output is not a sanitizer (MD03).

### 3.7 Failure behaviour

Every non-success maps to a fallback; none produces an `<img>`:

| Reason | Cause |
|--------|-------|
| `no_ir` | `MermaidIrSource` returned `null` (no cached envelope, no binary) |
| `unsupported_family` | envelope `status: "unsupported"` |
| `parse_error` / `unsupported_syntax` | envelope `status: "error"` (message shown) |
| `bound_exceeded` | any §3.5 bound |
| `invalid_envelope` | not JSON, unknown `schema_version`, bad reference/value |
| `invalid_svg` | dialect validator rejected the output |

The fallback figure is the existing code figure for the fenced source followed by a
visible `<p class="diagram-note" role="note">` that says the diagram could not be
drawn, why, and where to see it (GitHub renders the same fence). A build
configured `requireDiagrams: true` (release) turns any fallback into a build
error instead.

### 3.8 Page and responsive contract

`<figure class="diagram">` containing `<img src alt width height loading="lazy"
decoding="async">`, a title-linked `<figcaption>`, linked description,
relation list and source `<details>`. CSS:
`img{max-width:100%;height:auto}` with the intrinsic `width`/`height` attributes
reserving aspect-ratio space (no layout shift, no JS). The figure is a block with
`min-width:0` so flex/grid parents cannot be forced wider. Diagrams are rendered
on an opaque light panel so connectors, arrowheads and labels keep contrast under
both colour schemes (the SVG cannot see the page theme). The qualified flowchart
subset uses Mermaid classic defaults: lavender `#ECECFF` nodes, `#9370DB` outlines,
dark `#333333` labels/connectors, 16px labels, 60px node height and 28px horizontal
padding. Author style values override these defaults. This is one coherent visual
baseline, not full Mermaid theme, shape or routing parity. Diagrams wider than the
320px viewport's 270px inner figure width remain at natural size in the MD03 local
scroll region; no shrink-to-fit density threshold is used:
a `role="region"` `tabindex="0"` labelled wrapper with visible instructions and a
link to the full-size asset. Slice 1 emits the region when natural width exceeds
270 CSS pixels and otherwise scales. Release qualification checks emitted HTML
for missing/generic alternatives, absent titles/descriptions, incomplete
relationships, duplicate or unresolved IDs, and unlabelled or unfocusable local
scrolling; failures identify the route and diagram occurrence.

### 3.9 Capabilities and Forme fit

| Component | Authority | Declared in |
|-----------|-----------|-------------|
| `mermaid-diagram-image` (TS lib) | none (pure) | `required_capabilities.json`: no capabilities |
| `MermaidIrSource` cache adapter | read one file under `data/diagrams/` | site/program boundary; reads through the existing `RepoIo`-style injected reader |
| `MermaidIrSource` process adapter (refresh program only) | spawn exactly the absolute-path file in `$MERMAID_TO_DIAGRAM_IR` (no PATH lookup; 30 s timeout; 64 KiB source cap; 16 MiB output cap); stdin write | the refresh program's `required_capabilities.json`; never in the library |
| Asset emission | none in the renderer; routes are yielded and emitted by `forme-emit-site-fs` as pages are | existing emit stage grant |

The refresh program validates both cached and freshly produced envelopes with the
renderer's own `readEnvelope` (schema, bounds, hash binding), reports a corrupt
cache file as `STALE`, and never writes an envelope the renderer would refuse. The
renderer and refresh program refuse a fence source over 64 KiB of UTF-8 before
hashing, cache lookup, or converter execution. Because JavaScript string length
is measured in UTF-16 code units and UTF-8 uses at least one byte per code unit,
a string longer than the byte limit is rejected before encoding. Only strings
at or below that length reach UTF-8 byte counting, which is bounded to at most
three bytes per code unit; the exact UTF-8 byte limit still governs acceptance,
including multibyte and surrogate-pair input.

Forme stages stay capability-typed: the renderer is a pure transform, and the
spawn is one explicit grant on one program, per rule 18.

## 4. Path (b): a pure-TypeScript Mermaid stack

Goal: Forme calls TS directly, in the browser build tool, the dev server and any
Node/Bun/Deno host, with no Rust toolchain, and the **same `PaintScene`** drives
SVG on the web and Skia/Metal/Direct2D/Cairo/GDI/wgpu/terminal natively.

### 4.1 Packages (new TS packages in dependency order)

| # | Package | Consumes | Produces |
|---|---------|----------|----------|
| 1 | `mermaid-lexer` | text | tokens (grammar-driven from `code/grammars/mermaid/*.tokens`, same files the Rust lexer uses) |
| 2 | `mermaid-parser` | tokens | per-family AST, spans on every node |
| 3 | `mermaid-to-diagram-ir` | AST | `diagram-ir` values; the MD04 wire model becomes its *test oracle*, not its transport |
| 4 | `diagram-ir` (extend) | — | groups/subgraphs, full shape set, edge-end markers, node roles (DG00 change, owned by DG spec) |
| 5 | `diagram-layout-graph` (extend) + new `diagram-layout-sequence`, `-chart`, … | IR + injected `TextMeasure` | layouted diagram |
| 6 | `diagram-to-paint` (extend) | layout + injected `TextShaper`/outlines | `PaintScene` (glyph runs or outlined paths, no font names required) |
| 7 | any `paint-vm-*` | `PaintScene` | SVG, canvas, ascii, native |
| 8 | `forme-diagram-provider` | source + options | `DiagramArtifact` (scene + semantics); the only thing Forme imports |

Order of delivery: 8 (interface, already present in slice 1 as `DiagramProvider`)
→ 5/6 text measurement and outlines (also benefits path (a)) → 1–3 for flowchart
and state → 4 extensions as the parser needs them → further families by the
frequency they appear in repository docs (sequence, ER, gantt, pie, class).

### 4.2 Conformance with the Rust engine

The Rust and TS parsers must agree on **shared golden fixtures**. The corpus
already exists: `code/grammars/mermaid/*-11.16.1-corpus.json` (+ visual corpora)
is the Mermaid 11.16.1 oracle both lexers use. For each fixture:
`source -> canonical IR JSON` must be byte-identical between the Rust bridge
(MD04 golden files) and the TS `mermaid-to-diagram-ir`. Disagreements are
recorded fixtures (xfail with reason), never skipped silently. Layout is
compared on structural invariants (no overlap, edge endpoints touch their nodes,
rank order) rather than coordinates until DG02 pins numeric parity. The Rust
engine remains the reference until the TS stack passes the corpus for a family.

### 4.3 What Forme consumes at each layer

| Layer reached | Forme can… |
|---------------|-----------|
| (a) today | `DiagramProvider` returning image + relations from an envelope |
| 3 done | stop needing the committed envelope cache and the Rust binary |
| 6 done | emit outlined, font-independent SVG; same scene to canvas/ASCII |
| 7 native | hand `DiagramArtifact.scene` to the native surface the document pipeline already targets (MD00/MD01 layout-IR "embedded paint fragment" leaf), with `semantics` feeding platform accessibility APIs |

## 5. Path (c): swapping (a) for (b) without changing pages

* Page markup is a function of `DiagramFigure` only. `MermaidIrSource` is the sole
  thing that changes: today "committed/spawned MD04 envelope", later "TS
  `mermaid-parser` + `mermaid-to-diagram-ir` in-process". Same `DiagramProvider`,
  same `<figure>`, same `/diagrams/<hash16>.svg` scheme.
* The asset hash is of output bytes, so the swap is visible *only* where output
  really changes, and the build report lists every changed asset. A parity run
  (both sources over every fence in the repository, compare SVG bytes) gates the
  switch per family.
* Markdown, `.mmd` files and the fallback behaviour do not change. GitHub keeps
  rendering the same fences.

## 6. Slices

| Slice | Content | Status |
|-------|---------|--------|
| 1 | This spec; `mermaid-diagram-image` TS package (envelope → artifact, provider, SVG dialect validator); products docs integration (`diagrams.ts`, `diagramFigure`); `refresh-diagrams.ts`; ONE pilot (`cli-builder-spec.md` §1.1 on `/products/cli-builder/docs/why-a-json-shaped-cli/`); committed envelope; responsive evidence | this change |
| 2 | MD04 merged; CI runs `refresh-diagrams.ts --check`; a process-adapter `MermaidIrSource` so cache misses build on demand; `.mmd` file support; the blog and landing-page sites | blocked on MD04 merge |
| 3 | Measured text: `TextMeasure` injection into layout; outlined glyph paths in `diagram-to-paint`; remove the system-font dependency; layout fixes for back edges and label collisions (DG02) | |
| 4 | TS lexer/parser/IR for flowchart + state with Rust-vs-TS golden conformance | |
| 5 | More families (sequence, ER, gantt, pie) in both IR and layout; groups in TS IR | |
| 6 | Native surface proof: same `DiagramArtifact.scene` through a Rust-side or native paint VM; Rust non-Apple text path or outlines | |

## 7. Known gaps at slice 1 (not claimed as passing)

* Labels use a generic system font in a vector image; box sizes come from an
  estimated width. Outlined text is slice 3.
* TS graph layout draws a back edge over the forward edge and can stack labels of
  parallel edges (observed on the CLI Builder state machine); acyclic graphs are
  clean. The pilot therefore uses an acyclic diagram.
* `refresh-diagrams.ts` exists and spawns the MD04 CLI, but MD04 is not merged, so
  nothing in CI can run it yet; the pilot envelope was produced by running it
  locally, and `--check` (no spawn) verifies the committed envelope matches the
  fence text. The site build itself never spawns a process.
* No dark-theme variant of the artwork; the opaque light panel is deliberate.
* Static analysis / sandbox gates for the new package follow the generic
  capability gates already in CI; no diagram-specific negative controls beyond
  the SVG dialect validator are claimed.

## 8. Evidence recorded for slice 1

* `mermaid-diagram-image`: 58 tests, 100% lines / 97% branches, including real Rust
  envelopes, bound tests at limit and limit+1, hostile labels, and one negative
  control per forbidden SVG construct.
* Products site: `npm test` (169 tests, including the two-clean-builds
  byte-identity test and the internal link check) and `npm run build` with the
  verifier's route inventory including the diagram asset.
* Pilot `/coding-adventures/products/cli-builder/docs/why-a-json-shaped-cli/`: Chrome
  at 320/360/390/768/1280 CSS px, light and dark, no page-level horizontal overflow;
  at 320-390 the drawing sits in the labelled, focusable scroll region (labels about
  13 px), at 768 and above it fits. PF02a (`quality:responsive`, from
  `claude/pf02-work`) still reports FAIL for the site overall because of findings
  that predate this change (`figure.code > pre` unnamed scroll regions and
  page-overflow on other routes); the three findings this change introduced (the
  unnamed source `<pre>`) were fixed, and the pilot route's only remaining finding is
  the pre-existing ASCII code figure further down the same page. Dark theme is not
  an audited state of that gate yet.
