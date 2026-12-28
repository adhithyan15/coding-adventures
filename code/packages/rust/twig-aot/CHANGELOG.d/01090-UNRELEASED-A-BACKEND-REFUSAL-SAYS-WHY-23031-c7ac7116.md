## Unreleased — a backend refusal says why (#23031)

**Breaking API change** to `AotError`.

- `AotError::BackendRefused` has a new field, `cause: BackendRefusal`, holding
  the x86-64 or ARM64 backend's `BackendError`. Before this both backends'
  reasons were thrown away. The message is now
  `backend refused function 'f': <cause>` instead of ending in
  `(untyped or unsupported op)`.
- `call_arm64_function_in_process` no longer reports a bad `(code, offsets)`
  pair as a backend refusal: a missing name is the new variant
  `MissingFunctionOffset`, and an offset past the end or between instructions
  is `BadEntryOffset`.
- No code generation change: object bytes are unchanged.
