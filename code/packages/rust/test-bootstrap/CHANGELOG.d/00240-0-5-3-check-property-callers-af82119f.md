## 0.5.3 — callers that set budgets use check_property_with

- The dsp-filters, fixed-point, game-clock, game-input-frame, graph,
  historical-web and typescript-warrant-ir tests that set non-default
  `max_retries` or `max_shrink_steps` now call `check_property_with` with
  the same values and no step or time limit. Test-only changes.
