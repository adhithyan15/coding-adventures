## Unreleased — the counter answers the shared vectors

### Added

- `tests/vectors.rs`: an input driver that runs the `mosaic-host-vectors`
  counter corpus against the real runtime (UI96 brick 1). The agent half is
  reported `NotLive` until the agent surface exists. No shipped code changes.
