### Fixed

- A program's sleep of unknown length (the cycle counter not running) is a
  `BoardFault`, and the clock then stays lost: `time.now_ms` faults and the
  runtime's `now_ms` stops, where it used to advance with each read (#24257).
