# Changelog

All notable changes to this package will be documented in this file.

## Unreleased

### Changed

- Migrated tests from Vitest (`vitest`, `@vitest/coverage-v8`, `vitest.config.ts`) to
  `@coding-adventures/test-bootstrap` and Node's native test runner
  (`node --test --experimental-transform-types`, `--test-coverage-lines=80`). BUILD now builds
  test-bootstrap first and runs `npm test`; added `BUILD_windows`.
- `latticePlugin` options gained optional narrow bridges `createServer`, `readFile` and `log`
  (plus the `SsrServer` type) so the plugin's transform / HMR / buildEnd paths can be tested
  with in-memory fakes. Defaults are the previous Vite `createServer`, `fs.readFileSync` and
  `console` behaviour.
- Tests 9 -> 20; line coverage 22% (vitest, which did not enforce its 80% threshold) -> 97%.

## [0.1.0] - 2026-03-28

### Added

- Initial plugin implementation
- `.lattice` file transform hook with Lattice → CSS transpilation
- HMR (Hot Module Replacement) support for `.lattice` files
- Configurable options: minified output, indent string
- CSS injection via `<style>` tags with `data-lattice` attribute
