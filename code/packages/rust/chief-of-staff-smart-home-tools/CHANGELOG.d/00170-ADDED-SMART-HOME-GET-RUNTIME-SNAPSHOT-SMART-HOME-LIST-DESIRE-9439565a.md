- Added `smart_home.get_runtime_snapshot`, `smart_home.list_desired_states`,
  and `smart_home.list_pairing_sessions` handlers over the D23 runtime read
  facade so Chief of Staff jobs can inspect automation backlog, reconciliation
  targets, and pairing ceremonies without bypassing runtime ownership.
