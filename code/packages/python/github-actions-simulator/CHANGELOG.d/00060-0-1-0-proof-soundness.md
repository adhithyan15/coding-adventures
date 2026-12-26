### Fixed

- I4 is checked over every job, including jobs that only a re-run would run.
- The circuit now includes job time-outs and runner loss; `Proof.note` lists
  what a proof covers.
- I1 and I7 are no longer "proved" when nothing can be published.
- The build and `check-dist` are recognised only in their canonical shapes;
  custom shells make a workflow unresolved.
- `load_workflow` turns `IndexError` and `AttributeError` from the YAML parser
  into `WorkflowError`.
- Path filters are matched in linear time without regular expressions.

### Added

- Differential tests for job-level status functions and a mutation harness for
  the encoder.
