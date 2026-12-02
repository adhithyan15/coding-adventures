# Changelog

All notable changes to `@coding-adventures/asciidoc` will be documented here.

## [Unreleased]

### Changed

- Migrated test runner from Vitest (`vitest`, `@vitest/coverage-v8`) to `@coding-adventures/test-bootstrap` + native Node test runner (`node --experimental-test-coverage --test-coverage-lines=80 --test`) via `tsconfig.test.json` (`dist-test/`).
- Added conditional `exports` in `package.json`, `BUILD_windows`, `.gitignore`, and regenerated `package-lock.json` with zero Vitest/Vite dependencies.

## 0.1.0 — Initial release

- `toHtml(text: string): string` convenience function combining parse() + render().
- Re-exports `parse` from @coding-adventures/asciidoc-parser.
- Re-exports `render` from @coding-adventures/document-ast-to-html.
- Re-exports all Document AST types for users who need them.
- 10+ end-to-end tests verifying headings, paragraphs, strong/emphasis,
  code spans, code blocks with language hints, lists, blockquotes, thematic
  breaks, and passthrough blocks.
