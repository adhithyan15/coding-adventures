# Changelog

## Unreleased

- **Security:** the lockfile resolves `semver` 7.8.6 (was 7.7.4), clearing
  GHSA-rfgr-cjwv-66j6 (moderate: denial of service through a slow regular
  expression in range parsing). `package.json` is unchanged. Development
  dependency only.

## 0.1.0

- Add the Rust-backed TypeScript `graph-native` package for DT00 graph.
