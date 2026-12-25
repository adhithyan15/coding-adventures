## Unreleased — `alloc_array` size threshold test (#22993)

- New test `alloc_array_threshold` runs the emitted code at
  `(i64::MAX - 8) / 8` and one above it.
