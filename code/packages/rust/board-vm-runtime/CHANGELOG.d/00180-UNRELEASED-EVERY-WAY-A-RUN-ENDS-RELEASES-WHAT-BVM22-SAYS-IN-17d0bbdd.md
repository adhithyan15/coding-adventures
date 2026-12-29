## Unreleased — every way a run ends releases what BVM22 says, in one pass

- BVM22 migration step 1, "Run-time faults and release". `Runtime::release_all`
  replaces `reset_vm` and releases everything in one pass: the pending DNS
  socket, every handle through its kind's close (GPIO, I²C, SPI, UART, CAN,
  TCP, UDP), every pin a `pwm.write` or `dac.write_u12` drove, and the LED
  matrix if a `led_matrix.frame` drove it; it empties the stack and locals.
  Every resource is attempted after one fails; the failed one stays recorded
  and every run is refused with the new `CleanupPending` until a later
  release succeeds.
- The run functions take a `RunEnd { background, keep }` and apply the
  release table themselves: a fault releases everything (keep ignored, cursor
  discarded) and returns `CleanupFailed` at the fault's offset if the release
  fails; a foreground `BudgetExceeded` releases everything and resets the
  cursor; a halt releases everything unless keep is set; a background budget
  stop releases nothing.
- `BoardHal` gains `const PIN_COUNT` and required methods with no defaults:
  `pwm_release`, `dac_release`, `led_matrix_release`, `i2c_close`,
  `spi_close`, `uart_close`, `can_close` and `fault_stop`. A port missing one
  does not compile. `BoardHal` is no longer object-safe.
- `pwm.write` and `dac.write_u12` record the pin before the HAL call (a pin
  at or beyond `PIN_COUNT` is `InvalidPin` with no HAL call);
  `led_matrix.frame` sets its flag before the call. Two fixed 32-byte
  bitmaps, with a compile-time assertion that `PIN_COUNT` is at most 256.
- New `holds_resources()` and `cleanup_pending()`.
- The interpreter's dispatch loop (`run_loop`) and `call` are unchanged; the
  PWM, DAC and LED matrix arms of `call_extended` changed (one bitmap write or
  flag store each), and the release now runs at the end of a run.
- Tests: `tests/release_p10.rs` checks the release table against a HAL that
  models every pin and controller, injecting each `HalError` at each call
  (including the release's own), over a program using every resource kind and
  60 generated ones, with keep set and clear, foreground and background. Its
  negative controls (release skipped on a fault, a foreground budget stop or
  a halt; release on a halt with keep; PWM recorded after the call; DAC or
  the matrix not recorded; the matrix release skipped; the pass stopping at a
  failed close; each bus close not reaching the HAL; the `PIN_COUNT` check
  removed) each fail it. The existing suites now run their slices with keep
  where they observe closes after the run.
