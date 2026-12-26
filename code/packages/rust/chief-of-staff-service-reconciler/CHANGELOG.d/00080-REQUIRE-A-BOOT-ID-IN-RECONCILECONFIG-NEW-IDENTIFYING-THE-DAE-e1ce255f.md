- Require a `boot_id` in `ReconcileConfig::new`, identifying the daemon run. A
  restart window recorded by a previous run is discarded rather than measured
  against this run's monotonic clock.
