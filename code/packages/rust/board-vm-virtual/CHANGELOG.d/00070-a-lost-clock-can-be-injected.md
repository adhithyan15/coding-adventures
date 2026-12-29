### Added

- The scenario fault `fault clock lost at_ms=<t>` and
  `VirtualBoard::schedule_clock_loss`: from `t` a program's sleep and
  `time.now_ms` are board faults and the runtime's clock stands still, until a
  restart (#24257).
