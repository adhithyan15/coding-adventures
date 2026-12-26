## Unreleased: bounded growth and work (CWE-407, CWE-770)

### Security

- A list of one item, or none, cost nothing to walk, so `print`, a dict key,
  `join` or ordering of a small chain of them ran for minutes before being
  refused (CWE-407). Every list visited now costs at least one unit, and one
  `join`, `print`, `%`, `format`, `dict`, `min` or `max` has one allowance.
- `==`, `!=`, `in`, `index`, `remove`, `sorted`, `min` and `max` are limited to
  `MAX_COMPARE_STEPS` (10,000,000) comparisons.
- `replace`, `*`, `+` and `range` work out the size of the result before
  building it, and refuse one over `MAX_TEXT_LENGTH` or the new
  `MAX_LIST_LENGTH` (1,000,000) with a `VMError` instead of a host
  `RangeError` (CWE-770). `append`, `insert`, `extend`, `split`,
  comprehensions, case changes, long `%` and `format` templates and local slot
  numbers are bounded the same way.
- `[] * 10**12` returns at once, and `range()` past 2^53 ends.

### Changed

- Strings and lists over the limits can no longer be built. Before, only text
  built by walking a value was limited.

### Added

- `tests/cwe-407-770-growth-and-work.test.ts`.
