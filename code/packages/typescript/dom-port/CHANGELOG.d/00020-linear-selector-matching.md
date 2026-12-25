## Unreleased

- Security (CWE-407, CWE-400): selector matching is now O(elements × parts).
  `query`, `queryAll` and `closest` walk the tree once, top down, instead of
  walking every candidate's ancestors, and each element's class list is split
  once and cached until the `class` attribute changes. A 1 MiB class above 200
  children took 3.9 s before.
- New budget field `maxSelectorSteps` (default 10,000,000): one query past it
  throws `DomBudgetError`. Selector semantics are unchanged; a differential
  test compares the matcher with a naive reference on random trees.
