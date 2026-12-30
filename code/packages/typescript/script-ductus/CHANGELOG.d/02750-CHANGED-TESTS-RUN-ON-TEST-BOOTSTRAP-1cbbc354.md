### Changed — tests run on test-bootstrap instead of vitest

- The suites run on Node's test runner with `@coding-adventures/test-bootstrap`
  (spec B06b, wave A7). `vitest`, `@vitest/coverage-v8`, `jsdom` and `vite` are
  no longer dependencies.
- `tests/resolve-ts.mjs` supplies the virtual inventory module through the same
  functions the Vite plugin uses. `script-inventory-plugin.ts` declares the plugin
  shape itself, so this package needs no Vite.
- The two well-formedness checks read the SVG with a strict XML reader in
  `tests/support/xml.ts` instead of jsdom's `DOMParser`.
- The `generate:*` scripts pass `--write` in place of Vite's `--mode write`.
- Removes an unused `ductusFor` import from ten suites; `strokes.ts` never
  exported it, which Node refuses and Vite ignored.
- Tests 6400 -> 6424: the 24 new ones check the XML reader. Coverage is now
  Node's (99.84 lines, 90.33 branches, 100 functions; not comparable with the
  V8/istanbul figures 95.45, 86.24, 97.77). Gates: 95 lines, 88 branches,
  95 functions.
