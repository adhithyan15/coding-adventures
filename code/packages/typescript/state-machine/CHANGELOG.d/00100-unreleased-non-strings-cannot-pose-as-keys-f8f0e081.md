## Unreleased - non-strings cannot pose as keys

- The PDA's `process`, `processSequence` and `accepts` refuse input symbols that
  are not strings; `accepts([undefined])` used to fire an end-of-input rule.
- `ModalStateMachine.switchMode`, `transitionKey` and constructor name checks
  refuse non-strings too.
- PDA rules are copied field by field before they are checked, so a rule built
  from a class with getters is no longer accepted and then never matched.
