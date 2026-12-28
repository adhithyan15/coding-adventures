## Unreleased — rng conformance moves to package level

- `BUILD` and `BUILD_windows` now run the independent rng-v1 corpus
  validator (`code/scripts/rng_conformance.py`) and its falsification
  tests. The build tool selects this package when the corpus, the
  validator, or its test file changes, so the repo-wide metadata CI step
  no longer runs these checks on every pull request (issue #21974). No
  library code changes.
