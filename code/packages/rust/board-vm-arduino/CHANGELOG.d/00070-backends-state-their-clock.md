### Changed

- `ArduinoBackend::read_clock_ms` is required, and the board passes it to the runtime:
  what a program's `time.now_ms` reads, so a backend that knows its clock has
  failed can fault the run (#24257).
