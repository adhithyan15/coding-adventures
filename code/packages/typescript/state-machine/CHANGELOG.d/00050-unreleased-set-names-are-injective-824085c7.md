## Unreleased - merged state names are injective

- `stateSetName` (and so `NFA.toDfa`) escapes backslash, comma, `{` and `}`
  inside member names. `{"a,b"}` and `{"a","b"}` used to become one DFA state,
  which changed the language. Names without those characters are unchanged.
- `minimize` uses the same names and throws `NAME_COLLISION` when a merged name
  is already another state's name, instead of fusing the two.
