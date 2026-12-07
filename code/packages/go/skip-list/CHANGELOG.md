# Changelog

## Unreleased

- Replace the base-level `FirstGreaterOrEqual` scan with an indexed lower-bound
  seek and share its traversal with exact lookup.
- Add a portable operation trace, comparator-order models, generated/fuzzed
  histories, allocation checks, and indexed traversal regression coverage.
