- Accept optional `restart_window` (milliseconds, at most one day) and
  `max_restarts_per_window` keys under `[hosts.defaults]`. Omitting them keeps
  the reconciler's defaults, so configs written before D18R R2 load unchanged.
  A window past the ceiling is refused rather than saturating into one that
  never elapses.
