# Changelog — @coding-adventures/forme-theme-classless

## Unreleased

- PF02: make `body` a centred block (`display: block` + auto margins) instead of a shrink-to-fit `inline-block`, which grew to the widest `<pre>` line and caused page-level horizontal overflow on phones. `body` now wraps long tokens (`overflow-wrap: anywhere`); `pre` scrolls inside itself (`overflow-x: auto`) and keeps its line breaks.

- Migrate test suite from Vitest to `@coding-adventures/test-bootstrap` and
  native `node --test` with `--experimental-transform-types` and
  `--experimental-test-coverage`.

## 1.0.0 — 2026-10-05

- Join the aligned stable Forme `1.0.0` package line targeting kernel API v2; see the [`forme-types` migration guide](../forme-types/MIGRATION-v2.md) for the breaking `RenderedPage` provenance and stage/plugin version changes.

## 0.1.0

- Add the reusable classless Forme `StyleDocument`.
- Include light tokens plus dark, narrow, and high-contrast contexts.
