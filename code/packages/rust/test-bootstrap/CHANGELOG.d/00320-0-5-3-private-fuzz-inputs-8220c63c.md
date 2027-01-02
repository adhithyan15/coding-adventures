## 0.5.3 — private inputs for guarded fuzzing

- `fuzz::Budgets` gains `private_inputs` (default `false`). The report
  never shows an input, but the process panic hook prints every captured
  panic and the engine may not replace it. A private campaign runs no
  minimization probe, stops at the first panic that unwinds out of the
  target (whether it is reported as a crash, a timeout or an OOM), and gives every
  captured panic the constant frame `msg:private`, so one panic reaches the
  hook, once, and the printed signature cannot confirm a guess at the input.
- A `Crash` the target returns keeps its kind and frames and does not stop
  the campaign. All panics of a private campaign share one signature, and
  nothing in it is minimized (#22650 section 4).
- Not covered: a panic the target catches itself and does not re-raise is
  invisible to the engine.
