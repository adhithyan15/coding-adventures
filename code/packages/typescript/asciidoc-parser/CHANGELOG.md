# Changelog

All notable changes to `@coding-adventures/asciidoc-parser` will be documented here.

## [Unreleased]

### Fixed

- Aligned `LinkNode`, `ImageNode`, and `AutolinkNode` fields in `inline-parser.ts` (and tests) with `@coding-adventures/document-ast` (`destination` instead of `url`) so `tsc` builds cleanly.

### Changed

- Migrated test runner from Vitest (`vitest`, `@vitest/coverage-v8`) to
  `@coding-adventures/test-bootstrap` and Node's native test runner
  (`node --test --experimental-transform-types` with
  `--experimental-test-coverage --test-coverage-lines=80`).
- Dropped `vitest.config.ts`; added `tests/resolve-ts.mjs`; regenerated
  `package-lock.json`.
- Replaced the 9 `toMatchObject` assertions with a local flat `expectMatch`
  helper (same per-field equality checks; test-bootstrap has no `toMatchObject`).
- BUILD now installs `document-ast` and `document-ast-to-html` and runs
  `npm run build` and `npm test`; added `BUILD_windows` aligned with `BUILD`.


## 0.1.0 — Initial release

- Block parser state machine covering all major AsciiDoc block types:
  headings (= through ======), paragraphs, code/listing blocks (----),
  literal blocks (....), passthrough blocks (++++), quote blocks (____),
  unordered and ordered lists with two-level nesting, thematic breaks ('''),
  and single-line comments (//).
- Inline parser with left-to-right character scanner covering: hard and soft
  line breaks, backtick code spans, strong (** and *), emphasis (__ and _),
  link: and image: inline macros, cross-references (<<...>>), bare URL
  autolinks, and https:// / http:// URLs with optional [text].
- [source,lang] attribute line support for code block language hints.
- Recursive parsing of quote block (____) content.
- Produces a DocumentNode conforming to the @coding-adventures/document-ast spec.
- 30+ unit tests covering all block and inline forms.
