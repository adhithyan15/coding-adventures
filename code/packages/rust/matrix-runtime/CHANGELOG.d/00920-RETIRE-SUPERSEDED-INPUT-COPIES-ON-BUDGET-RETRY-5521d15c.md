## [Unreleased] — Retire superseded input copies on budget retry

Add opt-in budget planning that can insert explicit frees after eligible
cross-executor F32 input transfers. Keep every schedule that already
fits and retry the original placement only after budget refusal. Preserve
transfer overlap, output bindings, and the original refusal when the
candidate still exceeds a limit.
