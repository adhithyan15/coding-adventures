## Unreleased — the native extension states its feature set

- `SimHal` has a constant `FEATURES` in place of `capabilities()`, and
  `validate` checks families against every feature a call needs (BVM22 step 3).
