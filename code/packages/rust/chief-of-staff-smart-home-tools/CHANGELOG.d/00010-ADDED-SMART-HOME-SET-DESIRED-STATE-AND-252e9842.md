- Added `smart_home.set_desired_state` and
  `smart_home.clear_desired_state` handlers over the D23 runtime mutation
  facade so Chief of Staff jobs can manage desired-state targets without
  owning validation, storage, or reconciliation semantics.
