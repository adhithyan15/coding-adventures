## Unreleased

### Changed

- Migrated tests from Vitest (`vitest`, `@vitest/coverage-v8`, `vitest.config.ts`) to
  `@coding-adventures/test-bootstrap` and Node's native test runner
  (`node --test --experimental-transform-types`, coverage gate `--test-coverage-lines=80`,
  `src/react.ts` still excluded from coverage). Added `BUILD_windows`; BUILD now builds
  test-bootstrap first. Test count 46 -> 48.
- Dependency inversion for host services: `composeMiddleware(middleware, log?)`,
  `loggerMiddleware(sink?)`, `MosaicStore` option `log`, and `devToolsMiddleware({ transport })`
  accept narrow injected interfaces (`MiddlewareLog`, `LoggerSink`, `DevToolsTransport`) so
  tests no longer spy on `console` or assign `globalThis.window`. The previous ambient
  `console` / `window.postMessage` behaviour remains the default for existing callers.

