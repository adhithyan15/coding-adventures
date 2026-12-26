## Unreleased — CI guards derived from the plan table

- New `--list append-only-globs` and `--list render-targets` print, one per
  line, what CI must forbid deleting and tracking. They are computed from
  `DOC_SHARD_PLANS` by `appendOnlyShardGlobs()` and `renderTargets()`, and
  touch no file.
- CI's two sharded-document guards (no deleted shard of an append-only
  history, no tracked rendered view) moved from the books workflow, where
  both lists were typed out by hand, to a step in `ci.yml`'s contracts job
  that reads them from `--list` (REPO01 1a-ii). The derived lists equal the
  hand-kept ones exactly: 147 globs and 171 paths.
- Three registered documents had no `.gitignore` line for their rendered view
  (`storage-leveldb-read-write`, `storage-lsm-run-store`, `dom-core`). Fixed,
  and every plan is now checked with `git check-ignore`.
- Security hardening from review: the per-document scope refuses `.`, `..`,
  unnormalised entry paths, trailing separators, and names Windows reads
  differently (trailing dot or space, device names, `:` streams); it no longer
  widens to where a parent symlink points outside the repository; control
  characters are stripped from a reported backlog subject; and the CLI refuses
  to run outside a repository checkout.
