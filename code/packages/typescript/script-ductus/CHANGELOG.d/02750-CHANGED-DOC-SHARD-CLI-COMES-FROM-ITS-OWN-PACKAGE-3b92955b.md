### Changed — doc-shard-cli comes from its own package

- **Changed (REPO01 1a):** `shard:docs`, `unshard:docs` and
  `check:doc-shards` run `../doc-shard/dist/cli.js` from the new
  `@coding-adventures/doc-shard` package instead of the copy that used to live
  in `human-language-data`. `BUILD` builds that package first. The commands
  and their output are unchanged.
