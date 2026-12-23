### Review follow-ups to `the same text as`

- The derivation check and the ambiguity search after it now share one
  budget (before, each had its own, so a pattern could spend twice the
  configured limits). A very long capture under the default budgets can now
  need them raised.
- The VM's comparison states are kept in a table that grows fallibly, in place
  of a `BTreeSet`.
