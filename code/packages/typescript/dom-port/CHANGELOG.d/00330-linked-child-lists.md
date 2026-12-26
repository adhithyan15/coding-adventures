## Unreleased

- Security (CWE-407, CWE-400): taking one child out of a list copied the
  list, so removing 99,000 children one at a time took 35 s. Child lists are
  now doubly linked: one removal or move costs the same whatever the length.
