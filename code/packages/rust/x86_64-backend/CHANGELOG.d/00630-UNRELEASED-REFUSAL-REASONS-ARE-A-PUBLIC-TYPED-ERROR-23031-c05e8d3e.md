## Unreleased — refusal reasons are a public, typed error (#23031)

**Breaking API change.** `compile_function`, `compile_function_with_relocs`,
`compile_function_with_globals` and `compile_function_with_globals_and_stackmap`
now return `Result<_, BackendError>` instead of `Result<_, String>`.

- `BackendError` is public (`UnsupportedOp`, `TooManyParams`, `MalformedInstr`,
  `Encoder`) and implements `Display` and `std::error::Error`. `EncodeError` is
  re-exported for the `Encoder` payload.
- `Display` prints exactly the string the functions returned before.
- No code generation change.
