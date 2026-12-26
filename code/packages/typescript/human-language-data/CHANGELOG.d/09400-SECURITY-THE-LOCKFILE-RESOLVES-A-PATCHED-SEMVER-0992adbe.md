### Security — the lockfile resolves a patched semver

- **Security:** the lockfile resolves `semver` 7.8.6 (was 7.8.5), clearing
  GHSA-rfgr-cjwv-66j6 (moderate: denial of service through a slow regular
  expression in range parsing). `package.json` is unchanged. Development
  dependency only.
