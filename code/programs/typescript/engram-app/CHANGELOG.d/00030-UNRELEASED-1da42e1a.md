## [Unreleased]

### Security

- `jsdom` `^31.1.0` (was `^25.0.0`) so the test tree resolves
  `parse5` 8.1.1 or later, clearing GHSA-wp8c-jm64-5g84 (high: denial of
  service). Test dependency only. jsdom 31 needs Node `^22.22.2`,
  `^24.15.0` or `>=26`; CI uses 22.23.5.

### Changed

- `main.tsx` now passes `globalThis.indexedDB` as the second argument to
  `IndexedDBStorage`, which takes its IndexedDB factory by injection instead of
  reading the global (Vitest-exit wave 41). Behaviour is unchanged: when the
  factory is missing, `open()` still rejects and the app falls back to
  `MemoryStorage`.
- Migrated the test suite from `vitest` / `@vitest/coverage-v8` /
  `@testing-library/jest-dom` to `@coding-adventures/test-bootstrap` and Node's
  native test runner (`node --import=./test/setup.mjs --test`), adding
  `test/loader.mjs` and `test/setup.mjs` and removing `vitest.config.ts`.
- Added `BUILD_windows` and updated `BUILD` to install and build
  `@coding-adventures/test-bootstrap` and run `npm run build` + `npm test`.

---

