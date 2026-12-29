## Unreleased: shared sim drops inside the net

### Fixed

- `SharedSim::with` and `open` drop the old board inside the panic net, as
  `close` does.
