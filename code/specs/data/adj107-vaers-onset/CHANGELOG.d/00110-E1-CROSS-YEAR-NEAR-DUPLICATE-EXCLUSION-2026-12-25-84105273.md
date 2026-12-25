## E1 cross-year near-duplicate exclusion (2026-12-25)

* `builder/crossyear.py`, with tests: marks the 2018 rows that nearly duplicate
  a 2019 train or dev row, with the method of `groups.py`. Fail-closed on input
  digests and on an empty side.
* `results/2018/crossyear.json` and README 19.14: 17 test P-all rows are
  excluded, and no labelled or answerable test row.

