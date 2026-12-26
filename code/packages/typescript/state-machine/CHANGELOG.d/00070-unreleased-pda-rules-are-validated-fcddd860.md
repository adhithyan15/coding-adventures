## Unreleased - PDA rules are validated

- The constructor refuses a rule with an unknown source or target state, input
  symbol, or stack symbol (read or pushed), and keeps its own copy of the rules.
- The input string `"\0null"` no longer fires an end-of-input rule: the rule
  index writes "no event" in a form no string can spell.
