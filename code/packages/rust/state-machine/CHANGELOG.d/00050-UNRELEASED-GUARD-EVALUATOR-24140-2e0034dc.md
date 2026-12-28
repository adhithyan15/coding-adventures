## [Unreleased] - injected guard evaluator (#24140)

### Security

- **Guarded transitions no longer fire unconditionally.** `from_definition`
  used to drop `TransitionDefinition.guard`.

### Added

- `GuardEvaluator`, `GuardContext`, `GuardError`, `EffectfulError`;
  `new_with_guards`, `from_definition_with_guards`,
  `EffectfulTransition::guarded_by`.

### Changed (breaking)

- `EffectfulStateMachine::new` and `from_definition` return `EffectfulError`
  instead of `String`. It converts into `String`, so `?` still works.
- `EffectfulTransition` has a new public field, `guard`.
- A guarded transition is refused without an evaluator, including by the DFA,
  NFA and PDA importers. An evaluator error fails the step.
- `to_definition` keeps guards and declares them.

