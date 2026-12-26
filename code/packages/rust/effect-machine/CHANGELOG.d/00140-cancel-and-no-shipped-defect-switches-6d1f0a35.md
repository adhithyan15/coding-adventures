- `Outbox::cancel(id)` withdraws a queued effect, so a machine can stop the rest
  of a job whose first part is in doubt or never started. Inside `handle` it
  applies at commit and a torn step cancels nothing. Each cancelled effect is
  reported once as `Lapsed::Cancelled` (new variant; breaking for exhaustive
  matches) and is never performed (EM-P16).
- The `mutants` feature and the public `Flaw` type are removed: a dependent
  could have enabled the defects. The switches now exist under `cfg(test)` only,
  guarded by `tests/no_test_hooks.rs`.
- The shell-driver documentation says what such a driver must supply itself.
- The fault sweep also checks cancellation and that nothing is performed at its
  deadline.
