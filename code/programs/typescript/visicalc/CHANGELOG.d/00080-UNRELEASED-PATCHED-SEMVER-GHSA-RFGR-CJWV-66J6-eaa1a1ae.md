## Unreleased — patched semver (GHSA-rfgr-cjwv-66j6)

- **Security:** the lockfile resolves `semver` 6.3.2 (was 6.3.1), clearing
  GHSA-rfgr-cjwv-66j6 (moderate: denial of service through a slow regular
  expression in range parsing). `package.json` is unchanged. Development
  dependency only.

