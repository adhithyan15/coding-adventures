## 0.5.3 — fuzz panic capture, budgets, allocation ceiling and property timeouts

- `fuzz_target` reports a panic in the target as a minimised `Crash` of kind
  `panic` instead of ending the test. `FuzzReport` gains `dropped_panics`,
  `timeout_witness` and `oom_witness`, and is `#[must_use]`.
- New `fuzz_target_with` and `FuzzLimits`: cooperative step budget, deadline
  with an injected clock, allocation ceiling over the counting allocator
  (detected, not prevented), and a private mode.
- New `check_property_with`: honours `max_retries` and `max_shrink_steps` and
  produces `property-timeout`. `check_property` is unchanged.
- New `capture` and `budget` modules. No new dependencies; `FuzzOptions` and
  `PbtOptions` are unchanged (#22650 sections 4 and 6).
