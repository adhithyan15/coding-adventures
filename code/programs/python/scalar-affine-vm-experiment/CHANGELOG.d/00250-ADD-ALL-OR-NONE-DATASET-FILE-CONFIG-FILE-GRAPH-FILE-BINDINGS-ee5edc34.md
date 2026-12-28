- Add all-or-none `--dataset-file`, `--config-file`, `--graph-file` bindings to
  train/resume, preserving checkout defaults and the existing4096-byte exact
  read adapter. Reject explicit empty/repeated selectors before reads; retain
  actual old-wheel missing-input and unknown-option RED observations.
