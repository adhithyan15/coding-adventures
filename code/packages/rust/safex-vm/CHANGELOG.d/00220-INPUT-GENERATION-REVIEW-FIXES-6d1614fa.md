### Input generation: review fixes

- `Example::covers` credited targets the text did not take (nested content, a
  second stop, a branch a position test forbids). A target is now credited only
  when the derivation is shown to be a parse; otherwise it is uncovered.
- `compare` no longer says it decided length 0 when it judged nothing, and no
  longer loses its witnesses when the product runs out inside a closure or
  step.
- Character classes are numbered by partition refinement instead of keyed by
  the sets that hold them, and charged to `max_state_bytes`.
- `worst_case` holds each run to the steps left and counts candidates.
- `near_misses` returns the misses found before a budget ran out, with the new
  `NearMisses::stopped`.
- Documented that confirming witnesses has a second allowance, and that
  `Coverage::Complete` is about pattern languages, not runtime limits.
