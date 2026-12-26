## Unreleased — #22950 — parameters are compiled only where they are bound

- Fix: a backend that ignores `Backend::run`'s `args` read every parameter as
  0 (`f(x) = x + 1` gave `f(2) = 1` compiled, 3 interpreted).
- New: `Backend::binds_params`, `false` by default. `JITCore` compiles a
  function with parameters only if it is `true`, and otherwise reports
  `RefusalReason::ParamsNotBoundByTier`. `GenericCirJit` binds them and says
  so. A third-party backend that binds parameters must now override it.
- The crate and README quick-start examples no longer give `add` parameters,
  because `NullBackend` does not bind them.
