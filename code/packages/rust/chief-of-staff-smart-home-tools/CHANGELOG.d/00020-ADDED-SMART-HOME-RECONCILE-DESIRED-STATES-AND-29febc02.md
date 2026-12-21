- Added `smart_home.reconcile_desired_states` and
  `smart_home.run_supervision_tick` handlers over the D23 runtime supervision
  facade so Chief of Staff jobs can run authorized reconciliation and
  supervisor ticks without owning D23 mutation logic.
