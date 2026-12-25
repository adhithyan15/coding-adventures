## Unreleased — #22856 — the wire format fails with typed errors, never a panic

- **Breaking: `serialise` returns `Result<Vec<u8>, EncodeError>`.** It no longer panics when a string, a list or `register_count` does not fit the wire's `u32` (nine `.expect`s removed).
- **Breaking: `DeserialiseError(String)` is replaced by the closed enum `DecodeError`.** Both error types are in the new `error` module, with stable codes (`IIR-D001`..`D011`, `IIR-W001`..`W002`), typed fields, a `Location` (function, instruction index, op; names are bounded) and two-sentence messages (LANG107 §2.13).
- **A hostile count no longer sizes an allocation.** A 54-byte stream could make the reader reserve 20 MB per list. Every count is now checked against the remaining input first (`CountExceedsInput`), and every reservation is fallible (`OutOfMemory`).
- **`deserialise` is stricter:** a destination flag or boolean operand other than 0 or 1 is `BadFlag`. `serialise` never wrote any other value.
- Not changed here: verification inside `deserialise` (#22829); the `register_count` clamp and trailing bytes before 1.3 (#22837).
- Tests: `tests/serialise_hostile.rs` (every truncation, bit flip and byte value, `u32::MAX` at every offset, seeded random bytes, one test per error kind, the oversized `register_count`) and `tests/serialise_allocation.rs`.
