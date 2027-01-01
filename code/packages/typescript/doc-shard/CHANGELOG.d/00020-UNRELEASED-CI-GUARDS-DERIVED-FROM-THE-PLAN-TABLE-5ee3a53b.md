## Unreleased — CI guards derived from the plan table

- New `--list append-only-globs` and `--list render-targets` print, one per
  line, what CI must forbid deleting and tracking. They are computed from
  `DOC_SHARD_PLANS` by `appendOnlyShardGlobs()` and `renderTargets()`, and
  touch no file.
- The Books workflow continues to guard append-only shard history and tracked
  rendered files during the package extraction. The standalone lists can be
  checked against those rules as the repository prepares to move the guard.
- Rendered views of the registered Go store histories and Rust DOM core are
  ignored. The package tests check every plan with `git check-ignore`.
- Security hardening from review: the per-document scope refuses `.`, `..`,
  unnormalised entry paths, trailing separators, and names Windows reads
  differently (trailing dot or space, device names, `:` streams); it no longer
  widens to where a parent symlink points outside the repository; control
  characters are stripped from a reported backlog subject; and the CLI refuses
  to run outside a repository checkout.
