# Changelog

## [Unreleased]

### Changed

- Added conditional `"exports"` (`development`/`module`/`types` -> `./src/index.ts`, `import` -> `./dist/index.js`) so Node ESM consumers resolve built `dist/index.js` while Vitest/Vite consumers keep resolving `src/index.ts`.

## 0.1.0

- Add the first TypeScript `jvm-class-file` package with conservative parsing,
  minimal class-file building, and constant-pool resolution helpers.
- Remove accidentally committed transpiled JavaScript, declaration, and source
  map outputs so the package only tracks its TypeScript sources.
