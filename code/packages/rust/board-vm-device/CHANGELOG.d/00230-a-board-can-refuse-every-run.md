- `BoardVmDevice::refuse_runs(reason)`: every `RUN` after it answers
  `ERROR_BOARD_FAULT` with that message and touches nothing, for firmware that
  finds at boot that it cannot run programs correctly (#24266).
