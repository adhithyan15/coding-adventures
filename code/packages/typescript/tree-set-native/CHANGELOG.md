# Changelog

All notable changes to `@coding-adventures/tree-set-native` will be documented in this file.

## Unreleased

- **Security:** the lockfile resolves `vite` 8.3.8 (was 8.3.4), clearing
  GHSA-p4f5-76q4-ffq7 (critical: remote code execution through a dev server
  exposed to the network). `rolldown` moves 1.2.14 to 1.2.18 with it.
  Development dependency only; `package.json` is unchanged.

## 0.1.0

- Added the Rust-backed native TreeSet addon for Node.js.

