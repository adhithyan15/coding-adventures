# Changelog — @coding-adventures/forme-style-lattice

## Unreleased

- Add `compileLatticeStyle`, the pure Lattice-source-to-CSS transform with an injected `LatticeCompiler` (FM04 section 9.7).
- Add `LatticeStyleError` carrying file, line and column; compile failures never return partial CSS.
- Reject compiled CSS containing a closing style tag, since the CSS is inlined into pages.
- Add `createTranspilerLatticeCompiler` (`src/transpiler.ts`), the binding to `lattice-transpiler`.

## 1.0.0 — 2026-10-05

- Join the aligned stable Forme `1.0.0` package line (first published as part of it).
