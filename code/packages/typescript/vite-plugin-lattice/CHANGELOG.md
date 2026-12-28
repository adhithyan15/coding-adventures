# Changelog

All notable changes to this package will be documented in this file.

## Unreleased

### Security

- **Security:** the lockfile resolves `vite` 8.3.8 (was 8.3.4), clearing
  GHSA-p4f5-76q4-ffq7 (critical: remote code execution through a dev server
  exposed to the network). `rolldown` moves 1.2.14 to 1.2.18 with it.
  Development dependency only; `package.json` is unchanged. npm also dropped
  stale lock metadata for the linked `../cli-builder` tree.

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
