## [Unreleased] - unsafe and unstratified rules are rejected

- Lowering rejects a rule with a head variable no positive literal binds, or
  a negated-literal variable no *earlier* positive literal binds
  (`LowerError::UnsafeVariable`), and a predicate cycle through `not`
  (`LowerError::NegationCycle`). Both used to be accepted and answered.
- `relate`, `observe`, argument-premise and `assert` facts with variables are
  rejected the same way.
- A state-machine presence guard whose search gave up now ends the run with
  `StateMachineOutcome::SearchLimit` instead of counting as false.

