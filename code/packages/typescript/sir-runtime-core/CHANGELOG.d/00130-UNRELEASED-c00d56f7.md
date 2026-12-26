## Unreleased

### Fixed

- The Windows standalone build now installs `sir-runtime-exceptions` and
  `sir-runtime-pairs` before the package install, matching the generic build's
  complete local prerequisite closure.
- Clean strict type-checks now install the Node declarations used by
  `process.stdout`; builtin dispatch callbacks carry explicit `Val` parameter
  types without changing runtime behavior.

