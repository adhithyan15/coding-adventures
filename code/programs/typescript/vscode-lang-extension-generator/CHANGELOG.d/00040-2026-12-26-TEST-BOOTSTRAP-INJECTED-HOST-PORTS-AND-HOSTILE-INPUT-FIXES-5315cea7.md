## 2026-12-26 - test-bootstrap, injected host ports and hostile-input fixes

- Tests moved from vitest to `@coding-adventures/test-bootstrap` on
  `node:test` (102 tests before, 150 after). No test spies on `process` or
  touches a real directory, except the entry-point and `tsc` checks.
- The logic moved to `src/generator.ts`. `generate`, `loadLanguageSpec` and
  `main` now take their filesystem and output as parameters; `src/index.ts` is
  the only file that touches Node. `required_capabilities.json` is new and
  records the hand-written bridge as a generation gap.
- Fixed: a `--language-spec` with a non-string keyword crashed partway through
  and left a half-written output directory. Specs are now shape-checked, and
  every file is built before any is written.
- Fixed: an empty keyword produced a grammar pattern that matched everywhere.
- Fixed: a line break in a comment marker put text outside the comment in the
  generated sample source.
- Fixed: a spec that was valid JSON but not an object, or a failure reading the
  command's own spec file, gave an internal `TypeError` or a rejected promise
  instead of a message and exit status 1.
- `BUILD` now also compiles the program with `tsc`.

