- Added `smart_home.list_workers` and
  `smart_home.get_worker_heartbeat_schedule` over the D23 runtime read facade
  so Chief of Staff jobs can inspect supervised bridge workers and heartbeat
  deadlines without mutating supervisor state.
