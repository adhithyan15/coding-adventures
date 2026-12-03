## Unreleased

### Changed

- Migrated test runner from Vitest (`vitest`, `@vitest/coverage-v8`) to `@coding-adventures/test-bootstrap` + native Node test runner (`node --experimental-test-coverage --test-coverage-lines=80 --test`) via `tsconfig.test.json` (`dist-test/`).
- Updated `BUILD`, added `BUILD_windows`, updated `package-lock.json` to build `@coding-adventures/test-bootstrap`, `@coding-adventures/compiler-ir`, and `@coding-adventures/jvm-class-file` first, and added `.gitignore`.
- Updated `writeClassFileWithStrategy` in `src/backend.ts` to fall back from `python3` to `python` on `ENOENT` so Windows environments where Python is installed as `python.exe` pass without a `python3` shim.
