- **Breaking:** `ChiefDaemonRuntime::bind` takes an `Arc<dyn ReconcileObserver>`.
  Reconcile reports were discarded; per-host failures and unreadable records are
  now reported to it (D18R R2c, #12138), deduplicated, rate-limited per host and
  summarised hourly at a five-second tick (the first failure of each class is
  always reported). When nothing succeeds for 3 ticks, or a tick fails
  internally, one `StorageUnhealthy` event is emitted; leaving needs 3 good
  ticks and storage changes are rate-limited. A regressed clock is reported as
  `TickFailed`, not as storage. The scheduler now calls
  `reconcile_scheduled`, so failing hosts are backed off.
