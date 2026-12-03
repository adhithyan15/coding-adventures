# Changelog

## Unreleased

- Add the TypeScript RESP protocol package.
- Migrated test runner from Vitest (`vitest`, `@vitest/coverage-v8`) to `@coding-adventures/test-bootstrap` + native Node test runner (`node --experimental-test-coverage --test-coverage-lines=80 --test`) via `tsconfig.test.json` (`dist-test/`).
- Fixed `RespDecoder.buffer` type annotation (`Uint8Array`) in `src/resp-protocol.ts` for strict `tsc` compatibility and added unit tests covering null values, partial frames, malformed inputs, and `RespDecoder` edge cases (97.96% line coverage).
- Updated `BUILD`, `BUILD_windows`, `tsconfig.json`, and `package-lock.json` to build `@coding-adventures/test-bootstrap` first, and added `.gitignore`.
