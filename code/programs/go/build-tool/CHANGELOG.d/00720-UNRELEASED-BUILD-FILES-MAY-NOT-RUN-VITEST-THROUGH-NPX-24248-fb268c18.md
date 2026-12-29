## [Unreleased] - BUILD files may not run Vitest through npx (#24248)

### Added

- Build-file validation rejects `npx vitest` and `npm exec vitest` in `BUILD`
  and every `BUILD_*` file, and names the locked command to write instead.

### Fixed

- Hand-written TypeScript `BUILD` and `BUILD_windows` files run
  `node node_modules/vitest/vitest.mjs run` with their former arguments.
  This entry covers those packages; they have no entry of their own.
- The `browser-extension-toolkit` scaffold template does the same. Its
  changelog is not yet sharded, so the change is recorded here.
