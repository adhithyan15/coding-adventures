# Changelog

## Unreleased

### Security

- **Security:** the lockfile resolves `semver` 6.3.2 (was 6.3.1), clearing
  GHSA-rfgr-cjwv-66j6 (moderate: denial of service through a slow regular
  expression in range parsing). `package.json` is unchanged. Development
  dependency only.
- **Security:** the lockfile resolves `semver` 6.3.2 (was 6.3.1), clearing
  GHSA-rfgr-cjwv-66j6 (moderate: denial of service through a slow regular
  expression in range parsing). `package.json` is unchanged. Development
  dependency only.

### Changed

- Migrated tests from Vitest (`vitest`, `vitest.config.ts`, jsdom) to `@coding-adventures/test-bootstrap`
  and Node's native test runner (`--experimental-transform-types`, `--test-coverage-lines=80`, coverage
  scoped to `src/**`). The test moved to `tests/` so `tsc -b` and the Pages build never type-check it.
  Tests 6 -> 15; the 6 originals are unchanged and `transpile-core.ts` is covered at 100% lines.
- The Lattice pipeline moved from `browser-transpiler.ts` into `transpile-core.ts` as
  `createLatticeTranspiler({ tokensText, grammarText })`, so the grammar text is a parameter.
  `browser-transpiler.ts` remains the Vite boundary: it imports the `?raw` grammar strings and exports
  the same `transpileLatticeBrowser`, so the playground code is unchanged.
- Kept: Vite and `@vitejs/plugin-react` for dev server and bundling. `BUILD` runs `npm test`; added
  `BUILD_windows`. The deploy workflow is untouched (it only runs `npm install` and `npm run build`).

### Fixed

- The playground builds again. `src/browser-transpiler.ts` inlined the Lattice
  grammar from `code/grammars/lattice.tokens` and `lattice.grammar`, which moved
  to `code/grammars/lattice/` in #13382; Vite could not resolve the old paths,
  so `vite build` failed and the Pages deploy had not published since. The
  imports now point at `grammars/lattice/`, and `deploy-lattice-docs.yml`
  watches `code/grammars/lattice/**` so a grammar change redeploys the site.
- `BUILD` now runs `npm run build` after the tests, so a broken bundle fails
  the package's own CI instead of first failing the deploy on main.
