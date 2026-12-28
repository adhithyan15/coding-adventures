## [Unreleased]

### Fixed

- `ts_binary()` now emits `npm ci --quiet` and
  `npm exec --offline -- vitest run --coverage`, the commands the Go build tool
  already runs, in place of `npm install --silent` and `npx vitest`, which can
  rewrite the lockfile or download a package (#24106).
