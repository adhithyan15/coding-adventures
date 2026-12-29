### Added

- `BoardHal::read_clock_ms`, what `time.now_ms` reads: a HAL that knows its
  clock has failed faults the run there (#24257). It is a required method: every
  implementation states what it answers.
