## Unreleased — #23050 — a run starts with an empty error slot

- Fix: `GenericCirJit::begin_run` now empties the error slot. A message
  pre-filled through `error_handle()`, or left by a direct `Backend::run`,
  no longer fails the next `JITCore` run.
