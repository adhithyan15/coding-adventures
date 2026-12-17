## [Unreleased]

### Changed

- The TypeScript templates no longer emit Vitest (issue #21878, spec B06
  Phase 1). Generated libraries and programs now use Node's built-in test
  runner plus `@coding-adventures/test-bootstrap`: the canonical `node --test`
  script, a `test-bootstrap` devDependency (`file:../test-bootstrap` for
  libraries, `file:../../../packages/typescript/test-bootstrap` for programs),
  a generated `tests/resolve-ts.mjs`, and test files importing from
  `@coding-adventures/test-bootstrap`. `vitest.config.ts`, `vitest`,
  `@vitest/coverage-v8`, `jsdom` and `@testing-library/react` are no longer
  emitted.
- Generated TypeScript `BUILD` files start with
  `# build-tool: deps=typescript/test-bootstrap`, install and build
  test-bootstrap first, then chain-install and build every transitive in-repo
  dependency leaf-to-root (previously they ignored the dependency order), and
  end with `npm test`. A matching `BUILD_windows` is now generated.
- The program template's component test is replaced by a pure `src/app-heading.ts`
  module with `tests/app-heading.test.ts`, so no DOM shim is needed; the
  browser behaviour stays covered by the Playwright e2e test.
- Tests: 134 -> 137, now asserting the new output including a negative check
  that no generated file mentions `vitest` or `jest`.
- Generated programs now point direct in-repo dependencies at
  `file:../../../packages/typescript/<dep>` instead of the sibling
  `file:../<dep>`, which resolved to another program. Generated BUILD lines
  install dependencies with `npm ci --prefix <dir>` so the working directory
  never moves between lines.
- Security: generated TypeScript BUILD lines are only written when every
  dependency path segment is `..` or kebab-case (transitive names come from
  other packages' package.json, not the validated CLI); the package.json
  `description` is emitted with `JSON.stringify`, so quotes and backslashes
  can no longer break or extend the JSON.
