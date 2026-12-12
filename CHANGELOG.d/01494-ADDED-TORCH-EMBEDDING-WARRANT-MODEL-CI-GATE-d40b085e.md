### Added Torch embedding Warrant model CI gate

- Add a required, path-selected CI job that runs the NN54 Torch embedding
  integer-model Warrant validator and its compiler tests. The job uses the
  existing CI detect/roll-up contract and claims model conformance only.
