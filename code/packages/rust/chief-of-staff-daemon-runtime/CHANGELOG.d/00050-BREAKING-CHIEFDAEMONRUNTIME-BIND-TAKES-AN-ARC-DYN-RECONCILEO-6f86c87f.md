- **Breaking:** `ChiefDaemonRuntime::bind` takes an `Arc<dyn ReconcileObserver>`.
  Reconcile reports were discarded; per-host failures and unreadable records are
  now reported to it (D18R R2c, #12138), deduplicated, rate-limited per host and
  summarised hourly at a five-second tick. When every host fails, or the tick
  itself does, one `StorageUnhealthy` event is emitted. The scheduler now calls
  `reconcile_scheduled`, so failing hosts are backed off.
