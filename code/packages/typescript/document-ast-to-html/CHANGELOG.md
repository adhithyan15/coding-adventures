# Changelog — @coding-adventures/document-ast-to-html

## Unreleased

- Migrate test suite from `vitest` / `@vitest/coverage-v8` to `@coding-adventures/test-bootstrap` and native `node --test --experimental-transform-types --experimental-test-coverage` (80% line threshold) with `tests/resolve-ts.mjs`; BUILD and BUILD_windows install and build test-bootstrap first, then run `npm run build` and `npm test`. Test count unchanged (53).
- **Security:** Fixed CodeQL `js/double-escaping` alerts (`#1887`–`#1888`) in
  `tests/fenced-block.test.ts` by replacing chained `.replaceAll(...)` HTML
  entity decoding with single-pass `decodeSyntaxSpanText` lookup decoding, and
  added a double-encoded `&amp;lt;` -> `&lt;` assertion.
- Code span serialization snapshots annotation fields before validation and
  encoding, ignores custom array iterators, and emits carriage returns as
  character references so browser `textContent` preserves CRLF and lone CR.
- Add opt-in `focusableCodeBlocks` render option: code blocks gain `tabindex="0" role="region" aria-label="Code sample, scrolls horizontally"` so horizontally scrollable code is keyboard-reachable and named (PF02). Default output is unchanged.

- Renders `fenced_block` through the existing escaped pre/code fallback. Only escaped `name` is a language class hint; full `info` is never interpolated into HTML and named fences execute no plugins.

## [0.1.0] — 2026-03-24

### Added

- Initial release of the Document AST → HTML renderer.
- `toHtml(doc: DocumentNode): string` — renders any Document AST to HTML.
- Full mapping from all 19 Document AST node types to HTML:
  - Block nodes: `document`, `heading`, `paragraph`, `code_block`,
    `blockquote`, `list`, `list_item`, `thematic_break`, `raw_block`
  - Inline nodes: `text`, `emphasis`, `strong`, `code_span`, `link`,
    `image`, `autolink`, `raw_inline`, `hard_break`, `soft_break`
- `RawBlockNode` / `RawInlineNode` rendering:
  - `format: "html"` → emit value verbatim
  - `format: other` → skip silently (not an error)
- URL sanitization:
  - Blocks `javascript:`, `vbscript:`, `data:` schemes to prevent XSS
  - C0 control character stripping before scheme detection
  - Safe schemes (irc://, ftp://, mailto://, etc.) pass through unchanged
- Tight vs loose list rendering:
  - Tight lists: `<li>text</li>` (no `<p>` wrappers)
  - Loose lists: `<li><p>text</p></li>`
- Full test suite covering every node type and edge cases.

### Extracted from

Extracted from `@coding-adventures/commonmark` as part of the Document AST
package split (spec TE00). The renderer logic is identical to what was in
`commonmark/src/html-renderer.ts`, adapted to use `RawBlockNode` /
`RawInlineNode` instead of `HtmlBlockNode` / `HtmlInlineNode`.
