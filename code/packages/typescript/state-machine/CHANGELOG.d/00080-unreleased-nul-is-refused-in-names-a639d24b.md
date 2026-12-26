## Unreleased - NUL is refused in names

- Every constructor and `transitionKey` refuse NUL in state, symbol, stack
  symbol and mode names, so two different pairs can no longer share a key.
- A transition or mode-switch key without exactly one separator is refused; a
  key with none used to be split wrongly and could be accepted.
