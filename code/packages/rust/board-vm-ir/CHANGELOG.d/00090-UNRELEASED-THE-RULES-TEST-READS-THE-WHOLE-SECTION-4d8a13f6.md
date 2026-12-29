## Unreleased — the rules test reads the whole section

- The test of BVM22's rules among bits stopped at the first blank line, so it
  passed while the specification gained two rules in a later paragraph. It now
  holds the whole section to `tests/feature_rules.snapshot` and fails on any
  text it does not recognise.
