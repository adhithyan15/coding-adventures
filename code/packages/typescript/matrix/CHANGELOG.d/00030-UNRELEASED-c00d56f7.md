## Unreleased

### Added
- Added a `MatrixBackend` contract plus pure-JS `CpuMatrixBackend` with
  `getMatrixBackend`, `setMatrixBackend`, and `resetMatrixBackend`, giving
  browser and host callers a shared dispatch point for dense numeric matrix
  operations.

### Changed
- Exposed `src/matrix.ts` as the package module entry so Vite/browser builds
  can bundle the Matrix implementation as ESM.
- Migrated test runner from Jest (`jest`, `ts-jest`, `@types/jest`) to
  `@coding-adventures/test-bootstrap` + native Node test runner
  (`node --experimental-test-coverage --test-coverage-lines=80 --test`) via
  `tsconfig.test.json` (`dist-test/`), removing `cross-spawn`
  (`GHSA-ghv9-86vm-4v8m`) from the dependency graph (`npm audit` reports 0
  vulnerabilities).
- Added `.js` suffixes to internal relative imports in `src/*.ts` for Node16
  compatibility alongside CommonJS, added `.gitignore`, and removed
  `jest.config.js`.

