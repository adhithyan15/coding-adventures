## Unreleased — pbt-v1 conformance runs from this package's BUILD

- `BUILD` and `BUILD_windows` now run the independent pbt-v1
  validator (`code/scripts/pbt_conformance.py`) and its
  falsification tests. The build tool selects this package when the
  corpus, the validator, its tests, or `tfv.py` change, so the
  repo-wide metadata CI step no longer runs them on every PR
  (issue #21974). No behaviour change.
