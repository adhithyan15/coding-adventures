## [Unreleased]

### Added

- Added the `definitions` module with `StateMachineDefinition`, state
  definitions, transition definitions, and machine-kind tags.
- Added export helpers for manually constructed DFAs, NFAs, and PDAs so they can
  feed the build-time state-machine compiler pipeline without runtime text
  loading.
- Added import helpers for `DFA`, `NFA`, and `PushdownAutomaton` so validated
  typed definitions can be reconstructed as executable machines.
- Added tests covering DFA, NFA, PDA, epsilon, multi-target, and stack-effect
  definition export behavior.
- Added definition import tests covering language preservation and rejection of
  invalid machine-kind, transition-target, epsilon, empty-event, and
  stack-effect shapes.
- Added an effectful transducer runtime for ordered tokenizer-style state
  machines with portable actions, consume flags, EOF handling, trace records,
  and definition round-tripping.
- Added a minimal HTML tokenizer skeleton test covering text buffering,
  start/end tag emission, and EOF effects.
- Allowed `$any` transitions to accept runtime events outside the declared
  alphabet when the current state has an `Any` fallback, which lets tokenizer
  wrappers process arbitrary Unicode text without declaring every code point.
- Added controlled runtime state hops for effectful transducers via
  `EffectfulStateMachine::set_current_state`, which lets wrapper runtimes model
  return-state flows without embedding host-language callbacks in definitions.

### Changed

- Moved State Machine Markup serialization out of this crate. Format-specific
  writers now belong in sibling serializer libraries.
- Extended `TransitionDefinition` with `actions` and `consume` fields so the
  shared typed definition layer can represent tokenizer/transducer effects.
- Extended the typed definition layer with profile metadata, lexer token/input/
  register/fixture declarations, typed matcher objects, and optional transition
  guards so build-time lexer tooling can lower `.lexer.states.toml` documents
  without embedding host-language code.

