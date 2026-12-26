## Unreleased

### Fixed

- The "Count Up" example did not compile: its loop variable had no type
  (`for i in 0..4`, now `for i: u4 in 0..4`).
