## Unreleased - source imports need no build

### Fixed

- Removed the `exports` map and the top-level `types` field added with the
  condensation work, so the package again declares only `main: src/index.ts`,
  like `state-machine` and `cli-builder`. A consumer that loads the package from
  source with tsx, Vitest or the repository's `.js`-to-`.ts` loader hook no
  longer fails with `ERR_MODULE_NOT_FOUND` for `dist/index.js` (#24070).

### Changed

- A packed tarball no longer sends Node to `dist/`. TypeScript still
  type-checks a packed install against `src/`, but plain Node refuses to strip
  types under `node_modules`. Running a packed install waits for a
  repository-wide publishing fix.
