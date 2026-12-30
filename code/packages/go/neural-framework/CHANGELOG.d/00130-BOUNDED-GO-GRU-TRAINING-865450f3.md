### Bounded Go GRU training

- Add fixed-step scalar-input GRU training with chronological vector states,
  reset-before and NN11 update-as-write gates, and full shared-parameter BPTT.
- Validate shape and numerical bounds and return immutable SGD updates with
  detached parameters and adjoints.
