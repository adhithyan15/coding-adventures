### Fixed

- Sleeps, blink cadence and `now_ms` use the DWT cycle counter, as `micros()`
  and `millis()` now do from the same Rust clock (`uno_r4_wifi_clock`), not
  `arduino-uno-r4-hal`'s `Delay`, a counted loop that slept at least three
  times as long as asked (#24257). `now_ms` is now time since boot, not the
  sum of sleeps. `arduino-uno-r4-hal` and `embedded-hal` are no longer
  dependencies.
