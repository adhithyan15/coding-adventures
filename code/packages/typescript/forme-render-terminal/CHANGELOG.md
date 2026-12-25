# Changelog — @coding-adventures/forme-render-terminal

## Unreleased

- **Security (CWE-407, #22713):** raw HTML now has attribute budgets, shared by
  all of one document's blocks: 100,000 attributes, and 2,097,152 code units of
  attribute names and values, counted for every element parse5 creates. Cloned
  formatting elements made the cost attributes x clones within the byte and node
  limits. Over budget throws `HtmlAttributeBudgetExceededError` (exported).
- **Security (CWE-400, #22713):** the document's 20,000-node budget now includes
  nodes the text walk never visits, such as `<template>` contents, which earlier
  blocks did not charge. The walk's boundary check now throws
  `HtmlNodeBudgetExceededError` instead of a plain `Error`.

- **Security (CWE-407):** the walk over parsed HTML looks for `id` once per
  attribute list instead of once per node. Rebuilt formatting elements share one
  list, so a tag with very many attributes could make the walk quadratic.

- **Security (CWE-400, #22700):** the 20,000-node raw HTML limit is now enforced
  while parse5 builds the tree, not after. Unclosed formatting tags are rebuilt
  in every later paragraph, so 37 KB could allocate about 4,000,000 elements. A
  per-parse tree adapter gets what is left of the document's budget and throws
  `HtmlNodeBudgetExceededError` (exported) with the same message as before. It
  also counts `<script>`, `<style>` and `<template>` contents, which the walk
  after the parse skips.

- **Security:** require `parse5` `^8.1.1` (was `^7.3.0`), clearing
  GHSA-wp8c-jm64-5g84 (high: denial of service). parse5 is a runtime
  dependency here; the renderer code is unchanged.

- Migrate test suite from `vitest` / `@vitest/coverage-v8` to `@coding-adventures/test-bootstrap` and native `node --test --experimental-transform-types --experimental-test-coverage` with `tests/resolve-ts.mjs`, and add `BUILD_windows` / `# build-tool: deps=typescript/test-bootstrap`.

- Accepts exact canonical fenced fields through existing bounded snapshots. Info/name must agree, nonempty payload must end with LF, and terminal text uses the existing escape/control filtering. Metadata is never executed or printed.

## 1.0.0 — 2026-10-05

- Join the aligned stable Forme `1.0.0` package line targeting kernel API v2; see the [`forme-types` migration guide](../forme-types/MIGRATION-v2.md) for the breaking `RenderedPage` provenance and stage/plugin version changes.

## 0.1.0 — 2026-10-04

### Added

- Pure `Stream<ContentNode> → Stream<TerminalBuffer>` renderer using resolved
  Style IR and validated per-route Interactivity IR.
- Safe ANSI rendering with explicit style, interactivity, raw-node, and asset
  degradation records plus exact provenance.
- Capability-free terminal artifact packager emitting deterministic `.ansi`
  and canonical `.degradations.json` files.
- Bounded descriptor snapshots, AST/HTML/output/artifact limits, renderer- and
  artifact-content-bound identity, ANSI/bidi hardening, portable file/ancestor
  collision checks, adversarial coverage, and live blog product proof.
