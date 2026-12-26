- Add `ReconcileConfig::with_restart_intensity`, defaulting to five restarts per
  sixty seconds. A zero window or count is refused rather than silently meaning
  "never restart".
