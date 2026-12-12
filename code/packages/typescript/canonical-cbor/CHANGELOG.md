# Changelog

## Unreleased

- Changed: migrated test runner from Vitest (`vitest`, `@vitest/coverage-v8`)
  to `@coding-adventures/test-bootstrap` + native Node test runner
  (`node --experimental-test-coverage --test-coverage-lines=80 --test`) via
  `tsconfig.test.json` (`dist-test/`).
- Changed: updated `BUILD`, `BUILD_windows`, and `package-lock.json` to build
  `@coding-adventures/test-bootstrap` first, and added `.gitignore`.
- Fixed: raised that same CBR01 portable-conformance test's timeout from 15s
  to 60s. On `build (windows-2025)` with ~490 packages building at once
  (#17972) it took 18.4s and timed out; it takes ~3.4s on an idle machine.
- Fixed: the CBR01 portable-conformance test (all 55 fixture cases,
  round-tripped through decode/encode/error-path checks) was failing CI
  intermittently by exceeding vitest's 5s default per-test timeout on loaded
  runners -- it takes ~10s on its own, an order of magnitude more than every
  other test in the file. Gave it an explicit 15s timeout rather than raising
  the suite-wide default, since nothing else here needs the extra room.

## 0.1.0 - 2026-08-26

- Add the native TypeScript CBR01 value model, bounded checked encoder, and
  strict canonical decoder with no production dependencies.
- Preserve the full unsigned 64-bit domain with `bigint`, enforce deterministic
  map order, strict Unicode, portable depth/output limits, atomic append, and
  the closed payload-blind error taxonomy.
- Consume all 55 language-neutral vectors, add adversarial allocation and
  mutability coverage, and enforce a 90% production line-coverage gate.
