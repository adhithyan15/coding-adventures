- **`tests/dependency-security.test.mjs`** and **`tests/main.test.mjs`** —
  native `node --test` suite with `--experimental-test-coverage` verifying
  the `minimatch` override and lockfile floors, `electron >= 43.8.1`,
  registry-only integrity hashes, window `webPreferences` hardening
  (`nodeIntegration: false`, `contextIsolation: true`), dev/prod URL loading,
  and platform lifecycle handlers.
