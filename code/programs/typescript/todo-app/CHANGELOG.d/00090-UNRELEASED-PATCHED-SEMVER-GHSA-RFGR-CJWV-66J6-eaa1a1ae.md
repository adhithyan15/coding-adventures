## Unreleased — patched semver (GHSA-rfgr-cjwv-66j6)

- **Security:** the lockfile resolves `semver` 7.8.6 (was 7.8.5, and 7.7.4
  under `app-builder-lib`), 6.3.2 (was 6.3.1) and 5.7.3 (was 5.7.2),
  clearing GHSA-rfgr-cjwv-66j6 (moderate: denial of service through a slow
  regular expression in range parsing). `package.json` gains an override for
  `semver` ranges below 7.8.6, because `app-builder-lib` pins `~7.7.3`,
  which has no patched release. Development dependency only.

