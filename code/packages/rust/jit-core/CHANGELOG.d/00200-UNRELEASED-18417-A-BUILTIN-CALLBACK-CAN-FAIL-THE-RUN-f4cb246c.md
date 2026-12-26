## Unreleased — #18417 — a builtin callback can fail the run

- `GenericCirJit`'s `CALL_BUILTIN` stops the run right after a callback that has recorded an error in the error slot. A callback captures `error_handle()` to do that, since it returns a plain `Value` and cannot return an `Err`. Before, the run went on with the callback's placeholder result, and the error only surfaced when `JITCore` drained the slot at the end. The check is one mutex lock per builtin call. `error_handle`'s doc states the contract. New test `a_callback_that_records_an_error_stops_the_run`. `lang-aot`'s McCarthy `car` / `cdr` use it to fail on a non-pair.

