- The tests' wait deadlines are 30 s, up from 10 s, for Windows' slower
  process creation. They bound the waits only; nothing waits longer when
  it succeeds.

### Added

