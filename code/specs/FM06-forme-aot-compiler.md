# FM06 — Forme AOT Compiler

> **Status:** Implemented through the completed Forme v1 release contract.
> **Scope:** Deterministic per-page dependency selection, incremental AOT
> caching, and static artifact emission after rendering.
> **Delivery owner:** The shipped `forme-aot-*` packages and their product
> compositions recorded in the
> [Forme completion roadmap](FM00-forme-completion-roadmap.md).

## Implementation status

| Surface | Status | Evidence / next step |
|---|---|---|
| Per-page Style IR slicing | Implemented | `forme-aot-css-slicer` is exercised by both live Forme sites. |
| Incremental slice cache | Implemented | `forme-aot-incremental-cache` plus `forme-aot-fs-cache`. |
| Page/style/script emission | Implemented | Page, HTML document, style-tag, script-tag, and bundle emitters exist. |
| Site metadata emission | Implemented | Sitemap, robots, discovery links, and deploy-manifest emitters exist. |
| Interactivity tree shaking | Implemented | FM-B060 composes exact renderer, script-asset, and deploy-route usage, while pages without selected islands remain zero-JavaScript. |
| Multi-backend release proof | Implemented | FM-B017 adds terminal buffers and a capability-free terminal artifact packager to the live blog fan-out. |

## 1. Purpose

FM06 is the canonical specification location referenced by the shipped
`forme-aot-*` packages. Those packages landed before this file, so this
document records their stable boundary and prevents their historical FM06
cross-references from pointing at a missing specification.

The AOT layer consumes validated IR plus exact per-page usage and emits the
smallest deterministic static artifacts required by each page. It does not
execute the pipeline ([FM03](FM03-forme-orchestrator.md)), define Style IR
([FM04](FM04-forme-style-ir.md)), or publish artifacts to an external target
([FM08](FM08-forme-deploy-runner.md)).

## 2. Inputs and outputs

Inputs are validated Content, Style, and eventually Interactivity values,
rendered-page usage records, and target configuration. Outputs are immutable
artifact values with canonical bytes, media types, logical routes, and
content-addressed hashes. The same inputs and configuration must produce the
same ordered output and hashes.

## 3. Per-page slicing

`forme-aot-css-slicer` intersects a validated `StyleDocument` with the exact
`usedStyle` identifiers reported for a page. It emits scoped CSS and a stable
content hash. Unknown identifiers are diagnostics, not an invitation to retain
unrelated rules silently. Aggregate pages that cannot expose an inspectable AST
may deliberately retain a complete trusted theme, as documented by FM04.

For Interactivity IR, the web renderer validates the route's document, resolves
every authored element reference against the rendered body, and preserves
declaration order in `usedIslands`. An explicitly authorized, reviewed-content
allowlist maps each selected `(packageName, export)` pair to one script `Asset`
identity and exact SHA-256 bytes; this stage does not claim FM02 authentication.
Element-reference resolution MUST retain HTML5 tree-construction semantics for
ignored start tags, foreign content, raw-text elements, and detached HTML
`template` contents. It MUST also handle at least 10,000 nested elements within
the ordinary test deadline; implementations may optimize parser bookkeeping
only when they can prove that the resulting element tree is unchanged.
Neither the renderer nor the AOT layer imports executable code while deciding.

#### Parsing limits for element-reference resolution

The rendered body is untrusted input to the HTML5 parser, so the check is
bounded while the tree is built, not after. The body is at most 8 MiB, and one
parse may create at most:

| Budget | Limit | Charged |
|---|---|---|
| nodes | 250,000 | every element (rebuilt and cloned ones too), comment and new text node |
| attributes | 1,000,000 | the length of an element's attribute list, each time an element is created |
| attribute text | 16,777,216 UTF-16 code units | the names and values in that list, each time an element is created |

The two attribute budgets are cumulative over a parse. HTML5's adoption agency
clones formatting elements with all their attributes, and the parser rebuilds a
key from every name and value for each clone, so the cost is attributes x clones
even when bytes and nodes are both within their limits. A body without clones
cannot reach the attribute text limit, which is twice the byte limit. Exceeding
a budget fails closed with a typed error: `HtmlNodeBudgetExceededError` or
`HtmlAttributeBudgetExceededError`.

The node limit was 1,000,000. A parse at that size peaked between 1.2 and 1.5 GB
of resident memory; at 250,000 it peaks near 400 MB. The largest document
measured in this repository (every tracked HTML file, and every Markdown file
rendered to HTML) builds 39,993 nodes, so the limit leaves a factor of six. It
binds before the byte limit for a body averaging under 34 bytes per node.

`RenderedPage` carries the exact `IslandId` to script-asset and digest bindings.
The static-site emitter verifies that list against `usedIslands`, recomputes the
reviewed digest, fingerprints only the referenced script assets, emits one
external module tag per distinct selected asset, and copies
the IDs unchanged into the deploy route. Script assets present in the input but
unused by every page are omitted. When `usedIslands` is empty, no module tag or
script asset is emitted.

## 4. Incremental cache

`forme-aot-incremental-cache` derives canonical keys from the validated IR,
sorted usage sets, active contexts, compiler version, and target options.
`forme-aot-fs-cache` supplies the filesystem backend. Corrupt, missing, or
version-mismatched entries fail open to recompilation and must never become a
successful artifact.

This cache is an AOT optimization. Pipeline-wide affected-set scheduling and
stream checkpoints remain FM03 responsibilities.

## 5. Artifact emission

The page and bundle emitters turn compiled bytes into immutable artifact
records. Emitters must reject path collisions, traversal, non-canonical input,
and hash mismatches before returning a deployable value. External publication
is intentionally deferred to FM08 so pure compilation retains no deployment
authority.

## 6. Package map

| Area | Packages |
|---|---|
| Slicing and cache | `forme-aot-css-slicer`, `forme-aot-incremental-cache`, `forme-aot-fs-cache` |
| Page composition | `forme-aot-page-emitter`, `forme-aot-page-bundle-emitter`, `forme-aot-html-doc-emitter` |
| Inline dependencies | `forme-aot-style-tag-emitter`, `forme-aot-script-tag-emitter` |
| Discovery and metadata | `forme-aot-meta-link-tags`, `forme-aot-rss-discovery-link`, `forme-aot-sitemap-emitter`, `forme-aot-robots-emitter`, `forme-aot-manifest-emitter` |
| Deployment handoff | `forme-aot-deploy-manifest-emitter` |

## 7. Related specifications

- [FM01](FM01-forme-kernel.md) — kinds, artifacts, revisions, and usage records
- [FM03](FM03-forme-orchestrator.md) — execution, caching, and reproducibility
- [FM04](FM04-forme-style-ir.md) — Style IR and `usedStyle`
- [FM05](FM05-forme-interactivity-ir.md) — normative interactivity contract
- [FM07](FM07-forme-cli-dev-server.md) — user-facing build and preview commands
- [FM08](FM08-forme-deploy-runner.md) — external publication boundary
