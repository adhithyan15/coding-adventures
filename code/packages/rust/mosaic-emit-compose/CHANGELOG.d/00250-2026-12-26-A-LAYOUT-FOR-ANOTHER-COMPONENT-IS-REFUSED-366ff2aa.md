## 2026-12-26 (A layout for another component is refused)

- `from_pipeline` and `from_pipeline_variant` returned `Ok` for `layout Other`
  paired with `component Card`. They now return
  `PipelineEmitError::ComponentNameMismatch`, before any other check, with both
  names escaped to ASCII and cut after 80 characters, so that two different
  names never read alike (#23592).
- `tests/alloc_budget.rs` gains the mismatch refusal's budget, and its
  identifier-check case now gives both files the same hostile name, so that it
  still reaches the check it is named for.

