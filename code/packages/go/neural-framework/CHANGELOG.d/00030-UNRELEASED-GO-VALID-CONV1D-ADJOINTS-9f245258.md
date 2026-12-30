## Unreleased — Go valid Conv1D adjoints

- Add bounded, valid single-channel Conv1D forward evaluation and binary64 input, shared-kernel, and bias adjoints.
- Check all-coordinate finite differences, overflow isolation and deterministic accumulation. Fuzz independently computed values and malformed shapes.

