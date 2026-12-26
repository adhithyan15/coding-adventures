## Unreleased

- Performance (CWE-407): the two-step tree change copied a list with `filter`
  even to take one node, which made 20,000 one-at-a-time removals take 7 s.
  One node is now taken with a native copy and splice.
