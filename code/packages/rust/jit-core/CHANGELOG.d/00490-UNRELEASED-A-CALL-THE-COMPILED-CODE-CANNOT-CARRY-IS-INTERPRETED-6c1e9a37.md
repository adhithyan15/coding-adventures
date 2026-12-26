## Unreleased — a call the compiled code cannot carry is interpreted

- Fix: an integer-hinted parameter handed a `Bool` aborted mid-run (Oct types
  a `bool` parameter `i64`). `JITCore` now asks the new
  `Backend::accepts_args` before running compiled code and interprets a call
  whose arguments the prologue cannot store.
- Fix: `PARAM_BOOL` no longer takes an `Int`; such a call is interpreted, so a
  compiled `ret` cannot turn the caller's `Int` into a `Bool`.
- Add `GenericCirJit::register_int_builtin` (and `CALL_BUILTIN_INT`): a
  declared integer result may be returned or forwarded, so those functions
  compile again.
- Remove the unused integer-only kind of `GLOBAL_LOAD`.
