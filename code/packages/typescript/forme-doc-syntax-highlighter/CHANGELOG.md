# Changelog

## Unreleased — Grammar-backed, source-preserving highlighting

- Replaced the interface-only stub with an injected UTF-16 range tokenizer,
  bounded source/token/range/span limits, stable fallback reasons, and recursive
  annotations for legacy and fenced code nodes.
- Added a separate first-party adapter for the repository JSON, TypeScript 5.8,
  and Lattice compiled grammar projections. Unsupported languages, lexer
  failures, and malformed ranges return escaped plain-source-ready spans.
- Added safe rendering support in `document-ast-to-html` and bound the same
  serializer in Products. Mermaid keeps its diagram rendering path.
- Added tests for real grammars, aliases, comments, Unicode, CRLF, escaped
  spellings, deterministic output, hostile injected ranges, size ceilings,
  surrogate boundaries, and nested AST traversal.

## 1.0.0 — 2026-10-05

- Join the aligned stable Forme `1.0.0` package line targeting kernel API v2; see the [`forme-types` migration guide](../forme-types/MIGRATION-v2.md) for the breaking `RenderedPage` provenance and stage/plugin version changes.
