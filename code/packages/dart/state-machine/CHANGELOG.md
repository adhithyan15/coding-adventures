# Changelog

## Unreleased

- Typed state-machine definitions (`MachineKind`, `StateMachineDefinition`
  and friends) with `toDefinition`/`fromDefinition` round-trips for DFA,
  NFA, and PDA, plus effectful transducer machines
  (`EffectfulStateMachine`) for tokenizer-style runtimes. Ports the
  reference `definitions` and `transducer` modules with their integration
  suites (25 mirrors).
- Introspection getters: `NFA.transitions`,
  `PushdownAutomaton.transitions/initial/accepting/initialStackSymbol`.

## 0.1.0

- Initial release.

