## [Unreleased] - Tests move to test-bootstrap

### Changed (test runner)

- Tests run on Node's own runner through `@coding-adventures/test-bootstrap` (spec B06b); `vitest`, `@vitest/coverage-v8` and `jsdom` are gone. DOM binding tests use a small in-memory fake element (`tests/fake-dom.ts`).
- The coverage gate rises from 80% to 95% (lines, branches, functions), and `BUILD` fails if a `src/` file is missing from the report.
- `semver` is no longer in the lockfile: it came in only through `@vitest/coverage-v8`.

### Added (injection, all optional, defaults unchanged)

- `devToolsMiddleware(options, host = globalThis)`: `window`, `WebSocket` and `performance` come from the `DevToolsHost` argument.
- `composeMiddleware(middleware, log = console)` and `loggerMiddleware(sink = console)`, the same as `mosaic-flux-react`.
- `defineMosaicElement(tag, class, options, registry = customElements)`.

### Changed (behaviour)

- Importing the package where there is no `HTMLElement` no longer throws: `MosaicHostElement` then extends an empty base class. In a browser it extends `HTMLElement` as before.
- Not covered any more: a real `customElements` implementation calling the lifecycle hooks. Tests call `connectedCallback` / `disconnectedCallback` themselves.
