### Fixed — Coordinate native timeout survival checks

- Replaced the fixed-sleep child marker with a ready/release handshake. Only
  the host can release output after timeout handling, so output written before
  a delayed timeout cannot be mistaken for survival.
- Added live-child, delayed-host-wait and omitted-cleanup controls. The latter
  deliberately leaves a child alive and must trigger the refusal assertion.
- Production native isolation, timeout budgets, flags and refusal assertions
  are unchanged. This repairs the PR #20917 hosted timeout regression.
