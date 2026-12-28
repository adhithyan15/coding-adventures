## Unreleased — the engine keeps no step trace (#23015)

- The lexer builds its `EffectfulStateMachine` with `without_trace()`, replacing
  the workaround that reset the engine every 4096 steps to drop its trace
  (#18814). No token or diagnostic changes.

