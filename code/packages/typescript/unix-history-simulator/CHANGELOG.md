# Changelog

## Unreleased

- Changed: migrated test runner from Vitest (`vitest`, `@vitest/coverage-v8`)
  to `@coding-adventures/test-bootstrap` + native Node test runner
  (`node --experimental-test-coverage --test-coverage-lines=80 --test-coverage-branches=80 --test-coverage-functions=80 --test`)
  via `tsconfig.test.json` (`dist-test/`).
- Changed: updated `BUILD`, `BUILD_windows`, and `package-lock.json` to build
  `@coding-adventures/test-bootstrap` alongside `@coding-adventures/sat-solver`,
  and added `.gitignore`.
- Reject invalid byte ranges with `EINVAL` and test UTF-8 byte offsets.

## 0.1.0

- Add separate filesystem, descriptor, kernel and shell components.
- Add portable traces and unit, bounded exhaustive, property, fuzz and SAT checks.
