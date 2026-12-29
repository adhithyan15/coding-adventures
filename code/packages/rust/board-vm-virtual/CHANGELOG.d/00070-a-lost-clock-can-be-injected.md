### Added

- The scenario fault `fault clock lost at_ms=<t> [permanent]` and
  `VirtualBoard::schedule_clock_loss`: from `t` a program's sleep and
  `time.now_ms` are board faults and the runtime's clock stands still. A
  restart clears that, unless the loss is `permanent`. A time before the
  current boot is refused (#24257).
