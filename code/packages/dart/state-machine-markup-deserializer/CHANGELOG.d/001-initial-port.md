# Changelog entry 1: initial state-machine-markup-deserializer port

Port the strict State Machine Markup reader to Dart: TOML-subset
parsing with byte-precise columns, typed definition building, and
phase 1 validation for DFA/NFA/PDA/transducer plus the `lexer/v1`
profile (47 error variants, full action vocabulary) — 37 tests (23
reference mirrors over two real lexer fixtures), 100% coverage,
fuzz-clean.
