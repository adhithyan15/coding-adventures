- **Security (CWE-427, dependency confusion):** `package.json` now asks for
  `@coding-adventures/rank-statistics` as `file:../rank-statistics`, not the
  registry version `0.1.0`. The lockfile already linked the sibling directory,
  so an install that resolved the manifest afresh could have taken a package of
  that name from the public registry. `BUILD` and `BUILD_windows` already
  install `rank-statistics` (after `test-bootstrap`) first.
