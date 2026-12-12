# Changelog

All notable changes to `@coding-adventures/indian-music-theory` will be documented in this file.

## 0.1.0

- Initial TypeScript (`IND01`) package implementation with full parity against `code/packages/rust/indian-music-theory/`.
- Added Zero-CVE hardened modules: `src/error.ts`, `src/_internal.ts`, `src/shruti.ts`, `src/scl.ts`, `src/raga.ts`, `src/tala.ts`, `src/ornament.ts`, `src/mpe.ts`, and `src/index.ts`.
- Added byte-identical `indian-music-theory.warrant`, `required_capabilities.json` (`capabilities: []`), `BUILD`, `BUILD_windows`, `README.md`, and test suites (`tests/theory.test.ts`, `tests/hostile_inputs.test.ts`, `tests/pbt.test.ts`).
