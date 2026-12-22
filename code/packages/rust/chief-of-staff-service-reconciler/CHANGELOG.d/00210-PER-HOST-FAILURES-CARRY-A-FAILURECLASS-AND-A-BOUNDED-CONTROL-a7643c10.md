- Per-host failures carry a `FailureClass` and a bounded, control-character-free
  `diagnostic()`. New `reconcile_due` takes a caller-owned `FailureBackoff` and
  skips a host that keeps failing (D18R R2c, #12138): after 3 failures it is
  skipped 1, 2, 4, ... up to 60 scheduled ticks, and listed in
  `ReconcileReport::backed_off()`. Never applied to a host wanted stopped, a
  quarantined host, or a start or stop failure. `reconcile_all` is unchanged.
  Diagnostics also drop U+2028, U+2029 and bidirectional controls.
