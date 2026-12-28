## Unreleased — plain imports resolve from source (#24114)

- Drop `exports`, whose `import` condition pointed plain Node and `tsx` at
  `dist/index.js`; `main` (`src/index.ts`) is now the only entry. Consumers
  link this package with `file:` and need not build it, so from a clean
  checkout `forme-doc-demo`'s `npm start` failed with `ERR_MODULE_NOT_FOUND`.
- A packed tarball no longer sends Node to `dist/`, and compiled code cannot
  be run by plain Node against this package without a TypeScript loader.
  Publishing built output is a repository-wide question, not solved here.
