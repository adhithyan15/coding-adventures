## [Unreleased] - unsafe and unstratified rules are rejected

- Lowering rejects a rule with a head variable no positive literal binds, or
  a negated-literal variable no *earlier* positive literal binds
  (`LowerError::UnsafeVariable`), and a predicate cycle through `not`
  (`LowerError::NegationCycle`). Both used to be accepted and answered.

