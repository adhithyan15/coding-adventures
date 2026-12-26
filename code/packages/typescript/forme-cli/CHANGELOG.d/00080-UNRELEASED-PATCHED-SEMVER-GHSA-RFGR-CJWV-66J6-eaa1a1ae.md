## Unreleased — patched semver (GHSA-rfgr-cjwv-66j6)

- **Security:** the lockfile resolves `semver` 7.8.6 (was 7.8.5), clearing
  GHSA-rfgr-cjwv-66j6 (moderate: denial of service through a slow regular
  expression in range parsing). `package.json` `files` now lists
  `CHANGELOG.d`, the sharded changelog, in place of `CHANGELOG.md`, so the
  published package keeps its changelog. Development dependency only.

