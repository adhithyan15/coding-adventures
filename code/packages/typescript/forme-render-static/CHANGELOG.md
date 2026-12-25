# Changelog — @coding-adventures/forme-render-static

## Unreleased

- **Security (CWE-400, #22713):** the interactive-body node budget is 250,000
  (was 1,000,000). A parse at the old limit peaked at 1.2 to 1.5 GB of resident
  memory; at the new one, near 400 MB. The largest document measured in the
  repository builds 39,993 nodes.
- **Security (CWE-407, #22713):** the parse now has cumulative attribute
  budgets: 1,000,000 attributes, and 16,777,216 code units of attribute names
  and values, counted for every element parse5 creates. The adoption agency
  clones formatting elements with all their attributes and re-sorts them each
  time, so 146 KB of markup took seconds and 733 KB took minutes, inside both
  the byte and node limits. Over budget throws `HtmlAttributeBudgetExceededError`
  (exported). The walk's one-node-stricter check now throws
  `HtmlNodeBudgetExceededError` instead of a plain `Error`.

- **Security (CWE-407):** the walk over parsed HTML looks for `id` once per
  attribute list instead of once per node. Rebuilt formatting elements share one
  list, so a tag with very many attributes could make the walk quadratic.

- **Security (CWE-400, #22700):** the HTML5 element-ID check now enforces its
  1,000,000-node budget while parse5 builds the tree, not after. Unclosed
  formatting tags are rebuilt in every later paragraph, so 37 KB could allocate
  about 4,000,000 elements (over 1 GB of heap) before the old check ran. A
  per-parse tree adapter throws `HtmlNodeBudgetExceededError` (exported) with
  the same message as before. Comments, text nodes and `<template>` contents now
  count towards the budget at parse time, including contents the ID walk skips.

- **Security:** require `parse5` `^8.1.1` (was `^7.3.0`), clearing
  GHSA-wp8c-jm64-5g84 (high: denial of service). parse5 is a runtime
  dependency here.
- Removed the private paragraph-scope cache around parse5's open-element stack.
  parse5 8.1.1 rewrote that stack (no `insertAfter`, sparse slots) and indexes
  it itself, so the ID check is now a plain `parseFragment` and stays linear on
  deeply nested documents. HTML5 tree construction follows parse5 8, which
  differs from 7.3.0 in some malformed `<select>` markup.

- Render code blocks with `focusableCodeBlocks` so scrollable `<pre>` regions are focusable and named (PF02).

- Migrated test suite from Vitest to `@coding-adventures/test-bootstrap` and native Node `--test --experimental-transform-types --experimental-test-coverage`.

- **Security:** Fixed CodeQL `js/polynomial-redos` alert (`#235`) in `publicUrl` (`src/index.ts:286`) by replacing `siteUrl.replace(/\/+$/, "")` with an O(N) trailing `'/'` loop (`charCodeAt(end - 1) === 47`), and added `tests/public-url.test.ts`.
- Projects fenced fallback as pre/code for used-style collection. HTML rendering delegates to the shared escaped renderer; full fence info is inert metadata.

## Unreleased

### Fixed

- Keep HTML5 element-ID resolution within the normal test deadline for deeply
  nested block-only documents by eliminating a provably redundant repeated
  parser scope scan, without raising timeouts or changing tree-construction
  semantics.

## 1.0.0 — 2026-10-05

- Join the aligned stable Forme `1.0.0` package line targeting kernel API v2; see the [`forme-types` migration guide](../forme-types/MIGRATION-v2.md) for the breaking `RenderedPage` provenance and stage/plugin version changes.

### Added

- Resolved image references now render as `forme-asset:` placeholders and
  populate `RenderedPage.usedAssets` without mutating the authored AST.
- Per-route FM05 documents now resolve every authored element reference against
  the rendered body and populate exact, declaration-ordered `usedIslands`.
- Explicitly authorized reviewed package/export mappings bind exact script
  asset identities and SHA-256 bytes without
  importing executable modules during rendering; static routes remain empty.

### Security

- Reject missing or ambiguous element IDs, raw-text/comment lookalikes,
  duplicate module mappings, accessors, proxies, sparse config arrays, and
  malformed package/export/asset identifiers. A configured route that matches
  no rendered page fails the completed stream instead of silently dropping JS.

## 0.2.0 — 2026-08-27

### Changed

- Accept a validated, resolved `StyleDocument` through renderer config; an
  unresolved named theme now fails with an actionable diagnostic.
- Match Style IR selectors against the emitted HTML element tree and record
  deterministic, source-ordered `RenderedPage.usedStyle` ids.
- Compile matched rules with `forme-aot-css-slicer` and inline only the
  current page's CSS. The renderer-owned `CLASSLESS_CSS` fallback is removed.
- Enable preference-driven dark styles by default and emit the browser
  light/dark color-scheme hint when the dark context is active.
- Keep raw trusted HTML safe from over-slicing by conservatively retaining all
  rules when exact element matching is impossible.

### Tests

- Cover Style IR validation, unresolved themes, per-page slicing, dark media
  output, selector matching, tight lists, table structure, and raw HTML.

## Unreleased

### Changed

- `ContentNode.route` is now required and authoritative. The renderer copies
  the route assigned by `forme-router` instead of independently re-deriving a
  URL, and unrouted input receives an actionable error.
- Removed `routeTemplate` and `formatRoute`; URL policy now lives exclusively
  in `forme-router`.
- Added optional `siteUrl`, `siteHomeRoute`, `rssRoute`, and `atomRoute`
  configuration. Routed pages now emit canonical URLs, excerpt descriptions,
  feed discovery, and a project-page-safe header link.
- `renderHtmlDocument` accepts an escaped header destination and trusted
  generated head tags; the fallback theme styles chronological indexes.
- Rendered pages carry the input node's logical and revision IDs through
  deterministic `OutputProvenance`. Kernel API v2 removes the legacy single
  `source` compatibility field and requires canonical provenance.

### Tests

- Added coverage for canonical routed input and the unrouted-input diagnostic.
- Added coverage for deployment-prefix composition, metadata escaping, feed
  discovery, and custom header links.
- Added coverage for revision-aware single-source provenance.

## 0.1.0 — 2026-05-15

Initial release. Fourth Forme stage of the blog v0 effort.

### Added

- `renderStatic` default-exported stage:
  - `consumes: streamOf(Kinds.ContentNode)`
  - `produces: streamOf(Kinds.RenderedPage)`
  - `capabilities: []` (pure transform)
  - `configSchema: { siteTitle?: string; routeTemplate?: string }`
- Per-input pipeline: derive route from `sourcePath` →
  `toHtml(document)` → resolve title → wrap in classless HTML5 doc.
- `deriveTitle(node, slug)` — three-step fallback
  (frontmatter.title → first H1 → slug); always returns non-empty.
- `slugify` + `formatRoute` duplicated from
  `forme-collect-chronological` (DRY violation called out in source).
- Classless theme (`theme.ts`) — system font stack, 38rem reading
  column, defaults for headings / lists / code / blockquote / hr /
  table / img.  Inlined in `<style>` (no external CSS request).
- `escapeHtml` — narrow set (`&`, `<`, `>`, `"`, `'`) for title /
  site-title contexts.
- Cancellation honoured between input nodes.

### Spec adherence

No deliberate divergences from FM00 / FM01.

### v0 simplifications (documented)

- **Single hard-coded classless theme.** Replaced when FM04 (Style IR)
  lands and a `forme-render-themed` sibling stage starts consuming a
  `StyleDocument`.
- **Routes derived locally** from `sourcePath` rather than from
  `Collection.entries[i].route`.  A v0.2 router stage will fold
  collection routes back onto `ContentNode.route`, at which point the
  duplicated `slugify` helper goes away.  Tracking note in `slug.ts`.
- **`usedStyle` / `usedIslands` / `usedAssets` all empty arrays.**
  These drive the AOT bundler's smallest-artifact decisions (FM06);
  static rendering doesn't have the inputs yet.
- **`meta.description` / `meta.canonicalUrl` null**, `meta.openGraph`
  / `meta.structured` / `meta.extra` empty.  Richer head metadata is a
  later concern; the title fallback already produces a usable `<title>`.
- **No sanitization.**  Renderer trusts the input Markdown — this is
  your own blog, you wrote the posts.  Multi-tenant pipelines must
  wire `@coding-adventures/document-ast-sanitizer` in between parser
  and renderer.

### Notes

- The duplicated slug logic (versus
  `forme-collect-chronological/src/slug.ts`) is intentional for v0.
  Standing up a shared utility package now would cost more in monorepo
  wiring (BUILD chains, lockfile drift, peer-dep graphs) than ~30
  lines saves.  Extract when a third stage needs it.
- Theme keeps `theme.ts` deterministic — no clock reads, no current-
  year footer.  The clock facility lives on `StageContext` if a future
  caller wants to inject a date.
- The renderer leaves a trailing newline on the HTML doc so emitted
  files match common Unix conventions.
