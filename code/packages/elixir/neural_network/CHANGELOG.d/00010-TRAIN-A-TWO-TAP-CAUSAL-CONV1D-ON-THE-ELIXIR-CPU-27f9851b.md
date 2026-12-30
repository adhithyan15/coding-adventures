### Train a two-tap causal Conv1D on the Elixir CPU

- Add [bounded two-tap causal Conv1D training](../../../../specs/NN06-elixir-causal-conv1d-training.md) with chronological F64 prediction and shared Tanh adjoints.
- Admit an explicit typed gradient provider and return a complete new model after validating the candidate.
- Verify analytic gradients, held-out history dependence, and immutable retry after an injected failure.
