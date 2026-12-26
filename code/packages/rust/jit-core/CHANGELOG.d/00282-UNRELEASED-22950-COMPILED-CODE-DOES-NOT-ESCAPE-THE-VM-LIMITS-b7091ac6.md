## Unreleased — #22950 — compiled code does not escape the VM limits, and caps nothing by default

- Fix: compiled code enforces no VM limit, so a compiled entry (or callee)
  could run past `max_instructions`. While `max_instructions` is set, or a
  depth or heap limit differs from a new `VMCore`'s, nothing runs compiled:
  cached code is withdrawn and the report says
  `RefusalReason::LimitsNotEnforcedByTier`. Temporary, until the tier honours
  fuel (LANG109 NJ09/NJ10).
- **Behaviour change:** `GenericCirJit` no longer caps backward jumps by
  default. The 100M cap counted over the backend's life and could end a program
  the interpreter completes. `DEFAULT_STEP_CAP` stays, for
  `with_step_cap`; an embedder that relied on the default for bounded
  execution must now ask for it, or set `VMCore::max_instructions`.
- An asked-for cap is now per run (`Backend::begin_run`), and hitting it is
  reported as `FunctionReport::limit_hit` (`Backend::take_limit_hit`,
  `TierLimit::BackwardJumps`), besides the `Err`.
