### Constructor types for toThrow and toBeInstanceOf

- TS-TB-TYPE: Fixed constructor parameter contravariance in `Expectation.toThrow` and `Expectation.toBeInstanceOf` (`src/matchers.ts`, re-exported via `src/index.ts`) by replacing `new (...args: unknown[]) => ...` with `Constructor<T = unknown> = abstract new (...args: never[]) => T`, so built-in (`RangeError`, `TypeError`), zero-arg, abstract, and custom typed-argument constructors type-check cleanly under `strict: true`. Added strict type-checked unit tests in `tests/matchers.test.ts`.
