## Unreleased — tests pin the minimatch security floor

- `test/dependency-security.test.mjs` checks that the `minimatch` override
  floors in `package.json` are at least `11.0.10` and that the lockfile resolves
  no release covered by GHSA-3924-r96c-gp9w. `npm test` and
  `npm run test:coverage` run it.
