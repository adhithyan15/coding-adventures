### Added Torch embedding Warrant model CI gate

- Add a required, path-selected CI job that runs the NN54 Torch embedding
  integer-model Warrant validator and its compiler tests. The job uses the
  existing CI detect/roll-up contract and claims model conformance only.
- Protect the named Torch payload against conditional execution, wrong working
  directories and shell failure masking. The already required metadata checker
  independently requires the Torch guard's plain invocation; its exact input is
  selected by the model gate. Preserve room for other models in the shared job.
