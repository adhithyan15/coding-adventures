## Unreleased — no backward-jump cap by default, and a typed limit (#23050)

`BasicCirJit` applied a 100-million backward-jump cap when given `None`, so a
long loop could end with an error compiled and complete interpreted.

- `max_steps: None` now means no cap. `DEFAULT_STEP_CAP` remains as a
  suggested value for embedders that want one; `step_cap()` reads the setting.
- An opted-in cap counts from zero on every program run
  (`Backend::begin_run`), and `JITCore::report()` names it as
  `TierLimit::BackwardJumps`.
- A failed compiled run (cap, division by zero, malformed bytecode) is now an
  `Err` from `JITCore` (`Backend::take_error`). It used to return `Ok` with
  the message left in the error slot, which `JITCore` now drains.

No caller in the repository relied on the default cap: `BasicCirJit` is only
constructed by this crate's tests.
- `begin_run` also empties the error slot, so a message pre-filled by the
  embedder or left by a direct `Backend::run` does not fail the next run.
