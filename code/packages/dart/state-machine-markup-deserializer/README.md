# coding_adventures_state_machine_markup_deserializer

Strict State Machine Markup reader for typed state-machine
definitions: parses `.states.toml` text (a TOML-compatible subset with
byte-precise errors) into validated `StateMachineDefinition` values.
Enforces the phase 1 profiles — DFA, NFA, PDA, transducer, and the
`lexer/v1` transducer profile — including resource limits, duplicate
detection, and the full lexer action vocabulary.
