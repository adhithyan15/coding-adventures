## Unreleased — test: cells built mid-incremental-cycle keep their fields alive

- New `incremental_cycle_traces_fields_of_cells_built_mid_phase` exercises the fix through the C ABI. The fix itself is in gc-core: objects allocated during an incremental mark are born grey, so their barrier-free initial fields are traced.
  - Mid-phase, each of 64 children (reachable at `start` only through a traced parent) is wrapped in a fresh pair cell. The cell's car is written without a barrier, exactly as `__dyn_pair_new` does.
  - The parent's slot is cleared and the cell is published to a registered global.
  - With newborns born black, all 64 children were freed; now none are.

