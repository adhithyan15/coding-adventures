# coding_adventures_state_machine_markup_serializer

State Machine Markup writer for typed state-machine definitions:
renders a `StateMachineDefinition` as deterministic `.states.toml`
text. Sorting is by scalar value (matching Rust bytewise order), and
control characters escape as TOML `\u{XXXX}`.
