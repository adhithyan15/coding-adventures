## Unreleased — fuzz-v1 conformance runs from this package's BUILD

- `BUILD` and `BUILD_windows` now run the independent fuzz-v1
  validator (`code/scripts/fuzz_conformance.py`) and its
  falsification tests, on the same selection terms as pbt-v1.
  The repo-wide metadata CI step no longer runs them on every PR
  (issue #21974). No behaviour change.
