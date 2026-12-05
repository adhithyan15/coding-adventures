### Fixed — Retain trusted native init and reap owned children

- Kept Bubblewrap's C PID-1 reaper instead of executing the native tool as
  init. A native tool can clear its own parent-death signal; the trusted init
  keeps lifetime protection outside that tool.
- Added a dedicated isolated Python subreaper for each call, with checked
  parent binding, cleared environment, empty stdin, a private bounded status
  channel, finite cleanup, and explicit failure/timeout outcomes. The caller
  retains its own process state and unrelated children.
- Added real parent-death-reset, caller-cancellation and adopted-zombie
  regressions, plus worker protocol and cleanup failure unit controls.
- Preserved the existing 120/900-second execution budgets, namespace and
  filesystem controls, warning baselines and refusal assertions.
