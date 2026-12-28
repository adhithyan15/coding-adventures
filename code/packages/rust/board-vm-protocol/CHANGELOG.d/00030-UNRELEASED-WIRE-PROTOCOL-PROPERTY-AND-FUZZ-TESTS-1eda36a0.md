## Unreleased — Wire protocol property and fuzz tests

- `tests/fuzz_properties.rs`: seeded round-trip properties for frames, COBS and message payloads, undersized-output checks, and random/mutated-input fuzzing of every decoder. No source change.
