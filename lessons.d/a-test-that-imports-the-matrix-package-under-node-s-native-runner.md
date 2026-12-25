---
category: BUILD files & dependency management
---

# A test that imports the matrix package under Node's native runner must select its compiled entry

**Date:** 2026-12-17

Migrating neural-framework, neural-graph-vm and xor-hidden-layer-trainer off Vitest, the first `node --test` run died with `ReferenceError: __dirname is not defined in ES module scope` from `matrix/src/backends/cpu-rust-napi.ts`. `matrix`'s `exports` map resolves the `node`/`import` conditions to its TypeScript source entry, which is CommonJS-flavoured; Vitest's transform hid this by injecting `__dirname`, Node's native ESM loader does not.

Fix: build `matrix` in the package's BUILD (`npm ci --ignore-scripts && npm run build` in `../matrix`) and add `--conditions=compiled` to the `node --test` command so the `compiled` export condition selects `dist/entry-node.js` (the same pattern `cas-matrix` already uses). Any package that runs `matrix` through the native runner needs both halves; the BUILD step alone, or the flag alone, fails.

Related trap from the same wave: dependencies whose `exports` point at `dist/` (`wasm-types`, `symbolic-ir`, `neural-network`, ...) must be built in BUILD before the native runner loads them, because Vitest used to resolve their `src` through `main`.
