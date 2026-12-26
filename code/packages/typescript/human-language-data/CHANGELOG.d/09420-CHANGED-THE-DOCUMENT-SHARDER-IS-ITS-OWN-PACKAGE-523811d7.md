### Changed — the document sharder is its own package

- **Changed (REPO01 1a):** the Markdown document sharder (`doc-shard.ts`,
  `doc-shard-cli.ts`, `doc-shard-legacy.ts` and `DOC_SHARD_PLANS`) moved to
  the new package `@coding-adventures/doc-shard`, which this package now
  depends on through `file:../doc-shard`. Its tests moved with it.
- `src/doc-shard-cli.ts` is now a thin wrapper that keeps the three names the
  corpus tests import (`DOC_SHARD_PLANS`, `defaultRepoRoot`,
  `unshardDocContents(root, plan)`) and reads through the package's real
  file port, scoped to the one document.
- `shard:docs`, `unshard:docs`, `check:doc-shards` and `backlog:id` run
  `../doc-shard/dist/cli.js`. `BUILD` and `BUILD_windows` build that package
  first.
- `local-deps.mjs` also builds a sibling whose entry point is compiled
  output (`"main": "dist/..."`) and missing, so `npm ci` here is still enough
  to run the tests locally.
