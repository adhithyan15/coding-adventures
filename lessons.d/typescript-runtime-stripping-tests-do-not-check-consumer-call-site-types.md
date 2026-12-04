---
category: TypeScript / JavaScript
---

# TypeScript runtime stripping tests do not check consumer call-site types

The `test-bootstrap` matcher regression used Node's `--experimental-strip-types`
to execute `.ts` tests, while the package `tsconfig` compiled only `src`. The
runtime tests passed, but their calls to `toThrow` and `toBeInstanceOf` were
never type-checked, so a public constructor-variance regression could escape.

Keep a small compile-only consumer fixture that imports the package's public
entry point and pass it to the locked local TypeScript compiler with `--noEmit`
and `--strict` from both platform BUILD files. Include accepted typed and
abstract constructors, plus `@ts-expect-error` cases for invalid arguments so
the test fails if the API becomes too broad as well as when it becomes too
narrow.
